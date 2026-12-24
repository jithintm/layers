//! Open, save, close and reopen against real files.
use super::*;
use crate::doc::Edit;

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let dir = std::env::temp_dir().join(format!("layers-tabs-{name}-{}", std::process::id()));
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

#[test]
fn a_file_with_a_chart_saves_in_place_and_keeps_it() {
    let dir = Dir::new("keep");
    let path = dir.file("rich.xlsx");
    fs::write(&path, include_bytes!("fixtures/rich.xlsx")).unwrap();
    let mut tabs = Tabs::default();
    let id = tabs.open_file(None, &path).unwrap();
    assert!(tabs.sessions[&id].losses().is_empty());
    tabs.sessions.get_mut(&id).unwrap().doc.set_input(0, 2, 3, "99").unwrap();
    for _ in 0..2 {
        let result = tabs.save_file(id, None, 0, false).unwrap();
        assert_eq!(result["status"], "saved", "{result}");
        assert!(files::scan_xlsx(&fs::read(&path).unwrap()).unwrap().iter().any(|w| w == "charts"));
        tabs.sessions.get_mut(&id).unwrap().doc.set_input(0, 2, 3, "98").unwrap();
    }
    // Another format, or a change that cannot be kept, still asks first.
    let s = tabs.sessions.get_mut(&id).unwrap();
    s.original = Some(Arc::new(b"not a file".to_vec()));
    let before = fs::read(&path).unwrap();
    let result = tabs.save_file(id, None, 0, false).unwrap();
    assert_eq!(result["status"], "lossy");
    assert!(result["info"]["warnings"].as_array().unwrap().iter().any(|w| w == "charts"));
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn unsaved_work_comes_back_after_a_crash() {
    let dir = Dir::new("crash");
    let path = dir.file("rich.xlsx");
    fs::write(&path, include_bytes!("fixtures/rich.xlsx")).unwrap();
    fs::write(dir.file("plain.csv"), "a,b\n1,2\n").unwrap();
    let copies = dir.file("copies");
    fs::create_dir_all(&copies).unwrap();

    let app = App::default();
    let store = crate::recovery::Store::at(copies.clone());
    let (rich, blank) = {
        let mut tabs = lock(&app.tabs);
        let blank = tabs.push(Session::blank().unwrap());
        tabs.sessions.get_mut(&blank).unwrap().doc.set_input(0, 1, 1, "draft").unwrap();
        tabs.open_file(None, &dir.file("plain.csv")).unwrap();
        let rich = tabs.open_file(None, &path).unwrap();
        let s = tabs.sessions.get_mut(&rich).unwrap();
        s.doc.structure(0, "insertRows", 3, 1).unwrap();
        s.doc.set_input(0, 3, 1, "kept").unwrap();
        (rich, blank)
    };
    let before = fs::read(&path).unwrap();
    let mut last = Last::default();
    // Nothing is copied while typing goes on; the next look finds it settled.
    copy_unsaved(&app, &store, &mut last);
    copy_unsaved(&app, &store, &mut last);
    assert_eq!(fs::read(&path).unwrap(), before, "the real file is not touched");
    assert_eq!(last.tabs.len(), 3);
    drop(app);
    let _ = (rich, blank);

    std::thread::sleep(std::time::Duration::from_millis(3));
    let next = crate::recovery::Store::at(copies.clone());
    let app = App::default();
    lock(&app.tabs).restore(&next);
    {
        let mut tabs = lock(&app.tabs);
        assert_eq!(tabs.order.len(), 3);
        let names: Vec<String> = tabs.order.iter().map(|id| tabs.sessions[id].name.clone()).collect();
        assert_eq!(names, ["Untitled.xlsx", "plain.csv", "rich.xlsx"]);
        let (a, b, c) = (tabs.order[0], tabs.order[1], tabs.order[2]);
        assert_eq!(tabs.active, c);
        assert!(tabs.sessions[&a].recovered && tabs.sessions[&a].doc.dirty());
        assert!(!tabs.sessions[&b].recovered && !tabs.sessions[&b].doc.dirty());
        assert_eq!(tabs.sessions[&c].doc.content(0, 3, 1).unwrap(), "kept");
        // It still knows the original, so saving keeps the chart and the inserted row.
        let result = tabs.save_file(c, None, 0, false).unwrap();
        assert_eq!(result["status"], "saved", "{result}");
        let saved = files::import("rich.xlsx", &fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved.content(0, 3, 1).unwrap(), "kept");
        // Giving up the draft leaves an empty workbook.
        let fresh = tabs.discard(a).unwrap();
        assert!(tabs.sessions[&fresh].untouched());
    }
    let mut last = Last::default();
    copy_unsaved(&app, &next, &mut last);
    copy_unsaved(&app, &next, &mut last);
    assert!(next.orphans().is_empty(), "{:?}", next.orphans());
}

#[test]
fn a_recovered_file_does_not_overwrite_a_newer_one() {
    let dir = Dir::new("newer");
    let path = dir.file("a.csv");
    fs::write(&path, "1\n").unwrap();
    let mut tabs = Tabs::default();
    let id = tabs.open_file(None, &path).unwrap();
    let s = tabs.sessions.get_mut(&id).unwrap();
    s.doc.set_input(0, 1, 1, "2").unwrap();
    let back = Session::recover(s.head(), Doc::restore(&s.doc.model.to_bytes(), s.doc.log()).unwrap(), None);
    fs::write(&path, "1000\n").unwrap();
    tabs.close(id);
    let id = tabs.push(back);
    assert!(tabs.save_file(id, None, 0, false).unwrap_err().contains("changed on disk"));
}

#[test]
fn a_restart_brings_back_tabs_and_the_newest_unsaved_work() {
    let dir = Dir::new("restart");
    let path = dir.file("rich.xlsx");
    fs::write(&path, include_bytes!("fixtures/rich.xlsx")).unwrap();
    fs::write(dir.file("plain.csv"), "a,b\n1,2\n").unwrap();
    let copies = dir.file("copies");
    fs::create_dir_all(&copies).unwrap();
    let app = App::default();
    let store = crate::recovery::Store::at(copies.clone());
    let (draft, rich) = {
        let mut tabs = lock(&app.tabs);
        let draft = tabs.push(Session::blank().unwrap());
        tabs.sessions.get_mut(&draft).unwrap().doc.set_input(0, 1, 1, "first").unwrap();
        let rich = tabs.open_file(None, &path).unwrap();
        tabs.open_file(None, &dir.file("plain.csv")).unwrap();
        tabs.sessions.get_mut(&rich).unwrap().recovered = true;
        tabs.sessions.get_mut(&rich).unwrap().doc.set_input(0, 9, 1, "rescued").unwrap();
        tabs.active = rich;
        (draft, rich)
    };
    let mut last = Last::default();
    copy_unsaved(&app, &store, &mut last);
    copy_unsaved(&app, &store, &mut last);
    // Typed a moment before, so the usual copying has not seen it.
    lock(&app.tabs).sessions.get_mut(&draft).unwrap().doc.set_input(0, 1, 1, "last word").unwrap();
    keep_all(&app, &store).unwrap();
    let before = fs::read(&path).unwrap();
    let _ = rich;

    std::thread::sleep(std::time::Duration::from_millis(3));
    let next = crate::recovery::Store::at(copies.clone());
    let app = App::default();
    lock(&app.tabs).restore(&next);
    {
        let tabs = lock(&app.tabs);
        let s: Vec<&Session> = tabs.order.iter().map(|id| &tabs.sessions[id]).collect();
        assert_eq!(s.len(), 3);
        assert_eq!(s[0].doc.content(0, 1, 1).unwrap(), "last word");
        assert!(s[0].doc.dirty() && !s[0].recovered, "an ordinary draft is not a rescue");
        assert_eq!(s[1].doc.content(0, 9, 1).unwrap(), "rescued");
        assert!(s[1].recovered, "still waiting for Keep or Discard");
        assert!(!s[2].doc.dirty());
        assert_eq!(tabs.active, tabs.order[1]);
    }
    assert_eq!(fs::read(&path).unwrap(), before);
    // A second restart straight away keeps it all once more, without leftovers.
    keep_all(&app, &next).unwrap();
    assert_eq!(next.orphans().len(), 0);
    let third = crate::recovery::Store::at(copies);
    assert_eq!(third.last().tabs.len(), 3);
}

#[test]
fn a_restart_is_refused_when_work_cannot_be_kept() {
    let dir = Dir::new("restart-refused");
    let app = App::default();
    let id = lock(&app.tabs).push(Session::blank().unwrap());
    lock(&app.tabs).sessions.get_mut(&id).unwrap().doc.set_input(0, 1, 1, "x").unwrap();
    let store = crate::recovery::Store::at(dir.file("not-there"));
    assert!(keep_all(&app, &store).is_err());
}

#[test]
fn a_restart_keeps_an_unedited_onedrive_workbook() {
    let dir = Dir::new("restart-remote");
    let copies = dir.file("copies");
    fs::create_dir_all(&copies).unwrap();
    let open = || {
        let loaded = files::open_bytes("rich.xlsx", include_bytes!("fixtures/rich.xlsx")).unwrap();
        let remote = Remote { id: "item".into(), etag: "v1".into() };
        let mut s = Session::from(loaded, "rich.xlsx".into(), None, Some(remote));
        s.doc.saved_revision = s.doc.revision;
        s
    };
    let app = App::default();
    let mut store = crate::recovery::Store::at(copies.clone());
    lock(&app.tabs).push(open());
    keep_all(&app, &store).unwrap();
    let mut app = app;
    // Twice, since the second restart starts from what the first one brought back.
    for _ in 0..2 {
        std::thread::sleep(std::time::Duration::from_millis(3));
        store = crate::recovery::Store::at(copies.clone());
        app = App::default();
        lock(&app.tabs).restore(&store);
        {
            let tabs = lock(&app.tabs);
            assert_eq!(tabs.order.len(), 1);
            let s = &tabs.sessions[&tabs.order[0]];
            assert_eq!(s.name, "rich.xlsx");
            assert!(!s.doc.dirty() && !s.recovered && s.original.is_some());
            assert_eq!(s.remote.as_ref().unwrap().etag, "v1");
        }
        keep_all(&app, &store).unwrap();
        assert!(store.orphans().is_empty());
    }
    let mut last = Last::default();
    copy_unsaved(&app, &store, &mut last);
}

const NOW: std::time::Duration = std::time::Duration::ZERO;

#[test]
fn earlier_versions_are_kept_and_open_as_copies() {
    let dir = Dir::new("versions");
    let (mut tabs, a) = start();
    tabs.versions = Some(Versions::at(dir.file("Versions")));
    let path = dir.file("Budget.xlsx");
    for text in ["one", "two", "three"] {
        type_in(&mut tabs, a, 1, text);
        assert_eq!(status(&mut tabs, a, Some(path.clone())), "saved");
    }
    let versions = Versions::at(dir.file("Versions"));
    let all = versions.list(&path);
    assert_eq!(all.len(), 2, "the first save replaced nothing");
    let (when, bytes) = versions.read(&path, &all[1].id).unwrap();
    let old = version_session(&path, when, &bytes).unwrap();
    assert_eq!(old.doc.content(0, 1, 1).unwrap(), "one");
    assert!(old.path.is_none() && old.name.starts_with("Budget (") && old.name.ends_with(").xlsx"), "{}", old.name);
    assert!(versions.read(&path, "../../Budget.xlsx").is_err());
    versions.keep(&path).unwrap();
    versions.keep(&path).unwrap();
    assert_eq!(versions.list(&path).len(), 3, "the same bytes are kept once");
    for n in 0..40 {
        fs::write(&path, format!("{n}")).unwrap();
        versions.keep(&path).unwrap();
    }
    let left = versions.list(&path);
    assert_eq!((left.len(), versions.read(&path, &left[0].id).unwrap().1), (30, b"39".to_vec()));
}

#[test]
fn a_file_saves_itself_only_when_that_is_safe() {
    let dir = Dir::new("autosave");
    let (mut tabs, a) = start();
    let versions = Versions::at(dir.file("Versions"));
    let path = dir.file("1.xlsx");
    type_in(&mut tabs, a, 1, "one");
    let untitled = blank(&mut tabs);
    type_in(&mut tabs, untitled, 1, "never saved");
    assert_eq!(status(&mut tabs, a, Some(path.clone())), "saved");
    type_in(&mut tabs, a, 1, "two");
    let tabs = Mutex::new(tabs);
    let save = || save_quiet(&tabs, &versions, NOW);
    let on_disk = || files::open_bytes("1.xlsx", &fs::read(&path).unwrap()).unwrap().doc.content(0, 1, 1).unwrap();
    assert!(save_quiet(&tabs, &versions, QUIET).is_empty(), "still being changed");
    lock(&tabs).sessions.get_mut(&a).unwrap().editing = true;
    assert!(save().is_empty(), "a cell is open");
    lock(&tabs).sessions.get_mut(&a).unwrap().editing = false;
    assert_eq!(save(), [a]);
    assert_eq!((on_disk().as_str(), dirty(&lock(&tabs), a), versions.list(&path).len()), ("two", false, 1));
    assert!(save().is_empty(), "nothing left to save");
    // The next one so soon after does not keep another version, and undo still works.
    type_in(&mut lock(&tabs), a, 1, "three");
    assert_eq!((save(), versions.list(&path).len()), (vec![a], 1));
    lock(&tabs).sessions.get_mut(&a).unwrap().doc.undo().unwrap();
    assert_eq!((save(), on_disk()), (vec![a], "two".into()));
    // Someone else wrote to it.
    std::thread::sleep(std::time::Duration::from_millis(20));
    let other = files::to_bytes(&Session::blank().unwrap().doc, "1.xlsx", 0).unwrap();
    fs::write(&path, &other).unwrap();
    type_in(&mut lock(&tabs), a, 1, "four");
    assert!(save().is_empty() && fs::read(&path).unwrap() == other);
    assert!(dirty(&lock(&tabs), untitled));
}

#[test]
fn autosave_leaves_files_it_cannot_keep_whole_and_csv_alone() {
    let dir = Dir::new("autosave-kinds");
    let versions = Versions::at(dir.file("Versions"));
    let (table, csv) = (dir.file("table.xlsx"), dir.file("a.csv"));
    fs::write(&table, include_bytes!("fixtures/table.xlsx")).unwrap();
    fs::write(&csv, "a,b\n1,2\n").unwrap();
    let mut tabs = Tabs::default();
    let (t, c) = (tabs.open_file(None, &table).unwrap(), tabs.open_file(None, &csv).unwrap());
    // A table's heading is what can't be changed in the file.
    tabs.sessions.get_mut(&t).unwrap().doc.set_input(2, 1, 1, "Thing").unwrap();
    type_in(&mut tabs, c, 1, "x");
    let before = fs::read(&table).unwrap();
    let tabs = Mutex::new(tabs);
    assert!(save_quiet(&tabs, &versions, NOW).is_empty());
    assert!(fs::read(&table).unwrap() == before && fs::read(&csv).unwrap() == b"a,b\n1,2\n");
    assert!(lock(&tabs).sessions[&t].refused.is_none(), "nothing changes on screen");
}

#[test]
fn a_copy_from_before_extras_still_brings_them_back() {
    let bytes = include_bytes!("fixtures/lists.xlsx");
    let loaded = files::open_bytes("lists.xlsx", bytes).unwrap();
    let mut s = Session::from(loaded, "lists.xlsx".into(), None, None);
    s.doc.structure(0, "insertRows", 1, 1).unwrap();
    let want = s.doc.extra().to_vec();
    let mut head = s.head();
    head.extra = None;
    let doc = Doc::restore(&s.doc.model.to_bytes(), head.log.clone()).unwrap();
    let back = Session::recover(head, doc, Some(bytes.to_vec()));
    assert_eq!(back.doc.extra(), want);
}

/// Slow on purpose, so only when asked for: `cargo test --release big_file -- --ignored --nocapture`.
#[test]
#[ignore]
fn how_long_a_big_file_takes_to_save_itself() {
    let dir = Dir::new("autosave-big");
    let (mut tabs, a) = start();
    let versions = Versions::at(dir.file("Versions"));
    let path = dir.file("big.xlsx");
    let rows: Vec<Vec<String>> = (1..=50_000).map(|r| (1..=10).map(|c| if c == 10 { format!("=A{r}*2") } else { format!("{}", r * c) }).collect()).collect();
    tabs.sessions.get_mut(&a).unwrap().doc.add_table("Big", &rows).unwrap();
    assert_eq!(status(&mut tabs, a, Some(path.clone())), "saved");
    type_in(&mut tabs, a, 1, "x");
    let tabs = Mutex::new(tabs);
    let began = std::time::Instant::now();
    let worst = std::thread::scope(|s| {
        let work = s.spawn(|| save_quiet(&tabs, &versions, NOW));
        let mut worst = std::time::Duration::ZERO;
        while !work.is_finished() {
            let asked = std::time::Instant::now();
            drop(lock(&tabs));
            worst = worst.max(asked.elapsed());
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(work.join().unwrap(), [a]);
        worst
    });
    println!("500,000 cells: {:?} in all, typing waits at most {worst:?}, {} bytes", began.elapsed(), fs::metadata(&path).unwrap().len());
}

#[test]
fn going_back_to_an_earlier_version_as_the_panel_says() {
    let dir = Dir::new("back");
    let versions = Versions::at(dir.file("Versions"));
    let path = dir.file("1.xlsx");
    let (mut tabs, a) = start();
    type_in(&mut tabs, a, 1, "first");
    status(&mut tabs, a, Some(path.clone()));
    versions.keep(&path).unwrap();
    type_in(&mut tabs, a, 1, "second");
    status(&mut tabs, a, None);
    let (when, bytes) = versions.read(&path, &versions.list(&path)[0].id).unwrap();
    let old = tabs.push(version_session(&path, when, &bytes).unwrap());
    assert!(tabs.save_file(old, Some(path.clone()), 0, false).unwrap_err().contains("another tab"));
    tabs.close(a);
    assert_eq!(status(&mut tabs, old, Some(path.clone())), "saved");
    assert_eq!(files::open_bytes("1.xlsx", &fs::read(&path).unwrap()).unwrap().doc.content(0, 1, 1).unwrap(), "first");
}
