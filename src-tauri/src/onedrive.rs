use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use base64::Engine;
use rand::Rng;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use url::Url;

use crate::doc::Res;

const SCOPES: &str = "offline_access User.Read Files.ReadWrite";
const CHUNK: usize = 16 * 320 * 1024;
pub const CONFLICT: &str = "onedrive-conflict";

#[derive(Clone)]
pub struct Endpoints {
    pub login: String,
    pub graph: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Endpoints {
            login: "https://login.microsoftonline.com/common/oauth2/v2.0".into(),
            graph: "https://graph.microsoft.com/v1.0".into(),
        }
    }
}

pub trait TokenStore: Send + Sync {
    fn load(&self) -> Option<String>;
    fn save(&self, token: &str) -> Res<()>;
    fn clear(&self) -> Res<()>;
}

pub struct Keychain;

impl Keychain {
    fn entry() -> Res<keyring::Entry> {
        keyring::Entry::new("dev.sheaf.app", "onedrive-refresh-token").map_err(|e| e.to_string())
    }
}

impl TokenStore for Keychain {
    fn load(&self) -> Option<String> {
        Self::entry().ok()?.get_password().ok()
    }
    fn save(&self, token: &str) -> Res<()> {
        Self::entry()?
            .set_password(token)
            .map_err(|e| format!("Keychain: {e}"))
    }
    fn clear(&self) -> Res<()> {
        match Self::entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(format!("Keychain: {e}")),
        }
    }
}

#[derive(Serialize, Clone, Debug)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub folder: bool,
    pub size: u64,
    pub etag: String,
    pub modified: String,
}

impl Item {
    fn from(v: &Value) -> Item {
        let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
        Item {
            id: text("id"),
            name: text("name"),
            folder: v.get("folder").is_some(),
            size: v["size"].as_u64().unwrap_or(0),
            etag: text("eTag"),
            modified: text("lastModifiedDateTime"),
        }
    }
}

pub enum Target<'a> {
    New {
        folder: Option<&'a str>,
        name: &'a str,
    },
    Existing {
        id: &'a str,
        etag: &'a str,
    },
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: u64,
}

pub struct Client {
    pub endpoints: Endpoints,
    store: Box<dyn TokenStore>,
    access: Option<(String, Instant)>,
}

fn http() -> Res<reqwest::blocking::Client> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|e| e.to_string())
}

fn encode_segment(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn check(response: reqwest::blocking::Response) -> Res<reqwest::blocking::Response> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    if status.as_u16() == 412 {
        return Err(CONFLICT.into());
    }
    let body: Value = response.json().unwrap_or(Value::Null);
    let message = body["error"]["message"]
        .as_str()
        .or_else(|| body["error_description"].as_str())
        .unwrap_or("request failed");
    Err(format!("OneDrive error {}: {message}", status.as_u16()))
}

fn random_token() -> String {
    let bytes: [u8; 32] = rand::thread_rng().gen();
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

impl Client {
    pub fn new(endpoints: Endpoints, store: Box<dyn TokenStore>) -> Client {
        Client {
            endpoints,
            store,
            access: None,
        }
    }

    pub fn signed_in(&self) -> bool {
        self.access.is_some() || self.store.load().is_some()
    }

    pub fn sign_out(&mut self) -> Res<()> {
        self.access = None;
        self.store.clear()
    }

    fn token_request(&mut self, form: &[(&str, &str)]) -> Res<String> {
        let response = http()?
            .post(format!("{}/token", self.endpoints.login))
            .form(form)
            .send()
            .map_err(|e| e.to_string())?;
        let token: TokenResponse = check(response)?.json().map_err(|e| e.to_string())?;
        if let Some(refresh) = &token.refresh_token {
            self.store.save(refresh)?;
        }
        let expires = Instant::now() + Duration::from_secs(token.expires_in.saturating_sub(60));
        self.access = Some((token.access_token.clone(), expires));
        Ok(token.access_token)
    }

    fn access_token(&mut self, client_id: &str) -> Res<String> {
        if let Some((token, expires)) = &self.access {
            if Instant::now() < *expires {
                return Ok(token.clone());
            }
        }
        let refresh = self.store.load().ok_or("Sign in to OneDrive first.")?;
        self.token_request(&[
            ("client_id", client_id),
            ("grant_type", "refresh_token"),
            ("refresh_token", &refresh),
            ("scope", SCOPES),
        ])
    }

    pub fn sign_in(&mut self, client_id: &str, open: impl FnOnce(&str) -> Res<()>) -> Res<()> {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let redirect = format!("http://localhost:{port}");
        let verifier = random_token();
        let state = random_token();
        let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(Sha256::digest(verifier.as_bytes()));
        let mut url = Url::parse(&format!("{}/authorize", self.endpoints.login))
            .map_err(|e| e.to_string())?;
        url.query_pairs_mut()
            .append_pair("client_id", client_id)
            .append_pair("response_type", "code")
            .append_pair("redirect_uri", &redirect)
            .append_pair("response_mode", "query")
            .append_pair("scope", SCOPES)
            .append_pair("state", &state)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256");
        open(url.as_str())?;
        let code = wait_for_code(listener, &state, Duration::from_secs(180))?;
        self.token_request(&[
            ("client_id", client_id),
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", &redirect),
            ("code_verifier", &verifier),
            ("scope", SCOPES),
        ])?;
        Ok(())
    }

    fn get(&mut self, client_id: &str, url: &str) -> Res<reqwest::blocking::Response> {
        if !url.starts_with(&self.endpoints.graph) {
            return Err("Unexpected address in OneDrive response.".into());
        }
        let token = self.access_token(client_id)?;
        check(
            http()?
                .get(url)
                .bearer_auth(token)
                .send()
                .map_err(|e| e.to_string())?,
        )
    }

    pub fn list(&mut self, client_id: &str, folder: Option<&str>) -> Res<Vec<Item>> {
        let graph = &self.endpoints.graph;
        let base = match folder {
            Some(id) => format!("{graph}/me/drive/items/{}/children", encode_segment(id)),
            None => format!("{graph}/me/drive/root/children"),
        };
        let mut url = Some(format!("{base}?$top=200"));
        let mut items = Vec::new();
        while let Some(next) = url.take() {
            let page: Value = self
                .get(client_id, &next)?
                .json()
                .map_err(|e| e.to_string())?;
            items.extend(
                page["value"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(Item::from),
            );
            url = page["@odata.nextLink"].as_str().map(String::from);
        }
        Ok(items)
    }

    pub fn download(&mut self, client_id: &str, id: &str) -> Res<(Item, Vec<u8>)> {
        let base = format!(
            "{}/me/drive/items/{}",
            self.endpoints.graph,
            encode_segment(id)
        );
        let meta: Value = self
            .get(client_id, &base)?
            .json()
            .map_err(|e| e.to_string())?;
        let item = Item::from(&meta);
        let bytes = self
            .get(client_id, &format!("{base}/content"))?
            .bytes()
            .map_err(|e| e.to_string())?;
        Ok((item, bytes.to_vec()))
    }

    pub fn upload(&mut self, client_id: &str, target: Target, bytes: &[u8]) -> Res<Item> {
        if bytes.is_empty() {
            return Err("There is nothing to upload.".into());
        }
        let graph = self.endpoints.graph.clone();
        let token = self.access_token(client_id)?;
        let client = http()?;
        let (url, behavior, etag) = match target {
            Target::New { folder, name } => {
                let parent = match folder {
                    Some(id) => format!("items/{}", encode_segment(id)),
                    None => "root".into(),
                };
                (
                    format!(
                        "{graph}/me/drive/{parent}:/{}:/createUploadSession",
                        encode_segment(name)
                    ),
                    "rename",
                    None,
                )
            }
            Target::Existing { id, etag } => (
                format!(
                    "{graph}/me/drive/items/{}/createUploadSession",
                    encode_segment(id)
                ),
                "replace",
                Some(etag),
            ),
        };
        let mut request = client
            .post(url)
            .bearer_auth(token)
            .json(&json!({ "item": { "@microsoft.graph.conflictBehavior": behavior } }));
        if let Some(etag) = etag {
            request = request.header("if-match", etag);
        }
        let session: Value = check(request.send().map_err(|e| e.to_string())?)?
            .json()
            .map_err(|e| e.to_string())?;
        let upload = session["uploadUrl"]
            .as_str()
            .ok_or("OneDrive did not return an upload address.")?;
        let total = bytes.len();
        for (i, chunk) in bytes.chunks(CHUNK).enumerate() {
            let start = i * CHUNK;
            let response = client
                .put(upload)
                .header(
                    "Content-Range",
                    format!("bytes {start}-{}/{total}", start + chunk.len() - 1),
                )
                .body(chunk.to_vec())
                .send()
                .map_err(|e| e.to_string())?;
            let response = check(response)?;
            if start + chunk.len() == total {
                let item: Value = response.json().map_err(|e| e.to_string())?;
                return Ok(Item::from(&item));
            }
        }
        Err("The upload did not finish.".into())
    }
}

fn respond(mut stream: &TcpStream, message: &str) {
    let body = format!("<!doctype html><meta charset=utf-8><title>Trellis</title><p style=\"font:16px -apple-system\">{message}</p>");
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

fn wait_for_code(listener: TcpListener, state: &str, timeout: Duration) -> Res<String> {
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        let Ok((stream, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let mut line = String::new();
        if BufReader::new(&stream).read_line(&mut line).is_err() {
            continue;
        }
        let path = line.split_whitespace().nth(1).unwrap_or("/");
        let Ok(url) = Url::parse(&format!("http://localhost{path}")) else {
            continue;
        };
        let param = |k: &str| {
            url.query_pairs()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.into_owned())
        };
        if param("state").as_deref() != Some(state) {
            respond(&stream, "Not found.");
            continue;
        }
        if let Some(code) = param("code") {
            respond(
                &stream,
                "Signed in. You can close this tab and return to Trellis.",
            );
            return Ok(code);
        }
        respond(&stream, "Sign in was not completed. Return to Trellis.");
        return Err(param("error_description").unwrap_or_else(|| "Sign in was cancelled.".into()));
    }
    Err("Sign in timed out.".into())
}
