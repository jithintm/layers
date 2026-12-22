//! Open, save, close and reopen against real files.
use super::*;
use crate::doc::Edit;

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let dir = std::env::temp_dir().join(format!("sheaf-tabs-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Dir(fs::canonicalize(dir).unwrap())
    }
    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn start() -> (Tabs, u32) {
    let mut tabs = Tabs::default();
    let id = tabs.push(Session::blank().unwrap());
    (tabs, id)
}

fn blank(tabs: &mut Tabs) -> u32 {
    tabs.push(Session::blank().unwrap())
}

fn type_in(tabs: &mut Tabs, tab: u32, r: i32, value: &str) {
    let edit: Edit = serde_json::from_value(
        json!({ "type": "input", "sheet": 0, "r": r, "c": 1, "value": value }),
    )
    .unwrap();
    tabs.sessions
        .get_mut(&tab)
        .unwrap()
        .doc
        .apply(edit)
        .unwrap();
}

fn cell(tabs: &Tabs, tab: u32, r: i32) -> String {
    tabs.sessions[&tab].doc.content(0, r, 1).unwrap()
}

fn status(tabs: &mut Tabs, tab: u32, path: Option<PathBuf>) -> String {
    let result = tabs.save_file(tab, path, 0, false).unwrap();
    result["status"].as_str().unwrap().to_string()
}

fn dirty(tabs: &Tabs, tab: u32) -> bool {
    tabs.sessions[&tab].doc.dirty()
}

#[test]
fn save_close_reopen() {
    let dir = Dir::new("reopen");
    let (mut tabs, a) = start();
    type_in(&mut tabs, a, 1, "one");
    assert_eq!(status(&mut tabs, a, None), "needsPath");
    assert_eq!(status(&mut tabs, a, Some(dir.file("1.xlsx"))), "saved");
    assert!(!dirty(&tabs, a));
    tabs.close(a);
    assert!(tabs.order.is_empty());
    let again = tabs.open_file(None, &dir.file("1.xlsx")).unwrap();
    assert_eq!(cell(&tabs, again, 1), "one");
    assert!(!dirty(&tabs, again));
}

#[test]
fn two_files_saved_closed_and_reopened() {
    let dir = Dir::new("two");
    let (mut tabs, a) = start();
    let b = blank(&mut tabs);
    type_in(&mut tabs, a, 1, "first");
    type_in(&mut tabs, b, 1, "second");
    status(&mut tabs, a, Some(dir.file("1.xlsx")));
    status(&mut tabs, b, Some(dir.file("2.xlsx")));
    tabs.close(a);
    tabs.close(b);
    let start = blank(&mut tabs);
    let one = tabs.open_file(Some(start), &dir.file("1.xlsx")).unwrap();
    let two = tabs.open_file(Some(one), &dir.file("2.xlsx")).unwrap();
    assert_eq!(tabs.order, [one, two]);
    assert_eq!(
        (cell(&tabs, one, 1), cell(&tabs, two, 1)),
        ("first".into(), "second".into())
    );
}

#[test]
fn repeated_saves_in_every_format() {
    let dir = Dir::new("repeat");
    for name in ["a.xlsx", "a.csv", "a.tsv"] {
        let (mut tabs, a) = start();
        type_in(&mut tabs, a, 1, "v1");
        status(&mut tabs, a, Some(dir.file(name)));
        for n in 2..5 {
            type_in(&mut tabs, a, n, &format!("v{n}"));
            assert_eq!(status(&mut tabs, a, None), "saved", "{name}");
        }
        tabs.close(a);
        let again = tabs.open_file(None, &dir.file(name)).unwrap();
        assert_eq!(cell(&tabs, again, 4), "v4", "{name}");
    }
    let leftovers = fs::read_dir(&dir.0).unwrap().count();
    assert_eq!(leftovers, 3, "temporary files left behind");
}

#[test]
fn opening_an_open_file_selects_its_tab() {
    let dir = Dir::new("twice");
    let (mut tabs, a) = start();
    type_in(&mut tabs, a, 1, "x");
    status(&mut tabs, a, Some(dir.file("1.xlsx")));
    let b = blank(&mut tabs);
    assert_eq!(tabs.open_file(Some(b), &dir.file("1.xlsx")).unwrap(), a);
    assert_eq!((tabs.order.clone(), tabs.active), (vec![a, b], a));
    // Unsaved edits survive being "opened" again.
    type_in(&mut tabs, a, 2, "unsaved");
    assert_eq!(tabs.open_file(None, &dir.file("1.xlsx")).unwrap(), a);
    assert_eq!(cell(&tabs, a, 2), "unsaved");
}

#[test]
fn blank_tab_is_reused_only_while_untouched() {
    let dir = Dir::new("blank");
    let (mut tabs, a) = start();
    type_in(&mut tabs, a, 1, "x");
    status(&mut tabs, a, Some(dir.file("1.xlsx")));
    tabs.close(a);
    let empty = blank(&mut tabs);
    let opened = tabs.open_file(Some(empty), &dir.file("1.xlsx")).unwrap();
    assert_eq!(tabs.order, [opened]);
    assert_ne!(opened, empty);
    tabs.close(opened);
    let edited = blank(&mut tabs);
    type_in(&mut tabs, edited, 1, "keep me");
    let other = tabs.open_file(Some(edited), &dir.file("1.xlsx")).unwrap();
    assert_eq!(tabs.order, [edited, other]);
    assert_eq!(cell(&tabs, edited, 1), "keep me");
}

#[test]
fn failures_change_nothing() {
    let dir = Dir::new("fail");
    let (mut tabs, a) = start();
    type_in(&mut tabs, a, 1, "x");
    fs::write(dir.file("broken.xlsx"), b"not a workbook").unwrap();
    assert!(tabs.open_file(None, &dir.file("broken.xlsx")).is_err());
    assert!(tabs.open_file(None, &dir.file("missing.xlsx")).is_err());
    assert_eq!((tabs.order.clone(), tabs.active), (vec![a], a));
    assert!(tabs
        .save_file(a, Some(dir.file("no/such/folder.xlsx")), 0, false)
        .is_err());
    assert!(dirty(&tabs, a));
    assert!(tabs.sessions[&a].path.is_none());
}

#[test]
fn save_as_cannot_take_over_a_file_open_in_another_tab() {
    let dir = Dir::new("clash");
    let (mut tabs, a) = start();
    type_in(&mut tabs, a, 1, "original");
    status(&mut tabs, a, Some(dir.file("1.xlsx")));
    let b = blank(&mut tabs);
    type_in(&mut tabs, b, 1, "intruder");
    let error = tabs
        .save_file(b, Some(dir.file("1.xlsx")), 0, true)
        .unwrap_err();
    assert!(error.contains("another tab"), "{error}");
    tabs.close(a);
    let again = tabs.open_file(None, &dir.file("1.xlsx")).unwrap();
    assert_eq!(cell(&tabs, again, 1), "original");
}

#[test]
fn changes_made_outside_are_not_overwritten() {
    let dir = Dir::new("outside");
    let (mut tabs, a) = start();
    type_in(&mut tabs, a, 1, "mine");
    status(&mut tabs, a, Some(dir.file("1.csv")));
    fs::write(dir.file("1.csv"), "changed elsewhere\n").unwrap();
    // Unedited tab: reopening shows the new contents.
    let fresh = tabs.open_file(None, &dir.file("1.csv")).unwrap();
    assert_eq!(cell(&tabs, fresh, 1), "changed elsewhere");
    // Edited tab: saving in place refuses, choosing a path still works.
    type_in(&mut tabs, fresh, 2, "my edit");
    fs::write(dir.file("1.csv"), "changed again, longer\n").unwrap();
    assert!(tabs.save_file(fresh, None, 0, false).is_err());
    assert!(dirty(&tabs, fresh));
    assert_eq!(status(&mut tabs, fresh, Some(dir.file("1.csv"))), "saved");
}

#[test]
fn a_deleted_file_is_written_again() {
    let dir = Dir::new("deleted");
    let (mut tabs, a) = start();
    type_in(&mut tabs, a, 1, "x");
    status(&mut tabs, a, Some(dir.file("1.xlsx")));
    fs::remove_file(dir.file("1.xlsx")).unwrap();
    type_in(&mut tabs, a, 2, "y");
    assert_eq!(status(&mut tabs, a, None), "saved");
    assert!(dir.file("1.xlsx").exists());
}

#[test]
fn several_sheets_saved_as_csv_stay_unsaved() {
    let dir = Dir::new("export");
    let (mut tabs, a) = start();
    type_in(&mut tabs, a, 1, "x");
    tabs.sessions
        .get_mut(&a)
        .unwrap()
        .doc
        .sheet_op("add", 0, "")
        .unwrap();
    assert_eq!(status(&mut tabs, a, Some(dir.file("1.csv"))), "exported");
    assert!(dirty(&tabs, a));
    assert!(tabs.sessions[&a].path.is_none());
}
