use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use crate::onedrive::{Client, Endpoints, Target, TokenStore, CONFLICT};

#[derive(Clone, Default)]
struct Memory(Arc<Mutex<Option<String>>>);

impl TokenStore for Memory {
    fn load(&self) -> Option<String> {
        self.0.lock().unwrap().clone()
    }
    fn save(&self, token: &str) -> Result<(), String> {
        *self.0.lock().unwrap() = Some(token.into());
        Ok(())
    }
    fn clear(&self) -> Result<(), String> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
}

fn server(log: Arc<Mutex<Vec<String>>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let own = base.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let stream: TcpStream = stream.unwrap();
            let mut reader = BufReader::new(&stream);
            let mut head = String::new();
            let mut length = 0;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                    break;
                }
                let lower = line.to_lowercase();
                if let Some(v) = lower.strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap();
                }
                head.push_str(&lower);
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let body = String::from_utf8_lossy(&body);
            log.lock()
                .unwrap()
                .push(format!("{head}{}", &body[..body.len().min(300)]));
            let (status, reply) = if head.starts_with("post /token") {
                (
                    200,
                    r#"{"access_token":"at","refresh_token":"new-refresh","expires_in":3600}"#
                        .to_string(),
                )
            } else if head.contains("if-match: stale") {
                (412, r#"{"error":{"message":"changed"}}"#.into())
            } else if head.starts_with("post ") {
                (200, format!(r#"{{"uploadUrl":"{own}/session"}}"#))
            } else if head.starts_with("put /session")
                && head.contains("content-range: bytes 0-5242879/")
            {
                (202, "{}".into())
            } else {
                (201, r#"{"id":"I1","name":"a b.xlsx","eTag":"e2"}"#.into())
            };
            let mut out = &stream;
            write!(out, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len()).unwrap();
        }
    });
    base
}

#[test]
fn uploads_in_chunks_without_auth_and_reports_conflicts() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let base = server(log.clone());
    let store = Memory::default();
    store.save("old-refresh").unwrap();
    let mut client = Client::new(
        Endpoints {
            login: base.clone(),
            graph: base,
        },
        Box::new(store.clone()),
    );
    let item = client
        .upload(
            "cid",
            Target::New {
                folder: None,
                name: "a b.xlsx",
            },
            &vec![7u8; 6 * 1024 * 1024],
        )
        .unwrap();
    assert_eq!((item.id.as_str(), item.etag.as_str()), ("I1", "e2"));
    assert_eq!(store.load().as_deref(), Some("new-refresh"));
    let requests = log.lock().unwrap().clone();
    assert_eq!(requests.len(), 4);
    assert!(requests[0].contains("grant_type=refresh_token"));
    assert!(requests[1].starts_with("post /me/drive/root:/a%20b.xlsx:/createuploadsession"));
    assert!(requests[1].contains("authorization: bearer at"));
    assert!(requests[2].contains("content-range: bytes 0-5242879/6291456"));
    assert!(requests[3].contains("content-range: bytes 5242880-6291455/6291456"));
    assert!(!requests[2].contains("authorization") && !requests[3].contains("authorization"));
    let stale = client.upload(
        "cid",
        Target::Existing {
            id: "I1",
            etag: "stale",
        },
        b"x",
    );
    assert_eq!(stale.unwrap_err(), CONFLICT);
}
