//! Unit tests for `src/project/session.rs`. Compiled as its `tests` module through the `#[path]` there, so
//! they reach private items.

use std::time::{Duration, SystemTime};

use super::*;

#[test]
fn recent_lists_existing_projects_last_worked_in_first() {
    let dir = crate::test_support::dir("session");
    let sessions = dir.join("sessions");
    fs::create_dir_all(&sessions).unwrap();
    for name in ["old", "new"] {
        fs::create_dir_all(dir.join(name)).unwrap();
    }
    let home = std::env::var("HOME").unwrap();
    let now = SystemTime::now();
    // Saved most recently first, so only the times can put them in order.
    for (name, root, ago) in [
        ("home", home.as_str(), 0),
        ("top", "/", 0),
        ("gone", dir.join("gone").to_str().unwrap(), 0),
        ("new", dir.join("new").to_str().unwrap(), 10),
        ("old", dir.join("old").to_str().unwrap(), 20),
    ] {
        let path = sessions.join(format!("{name}.json"));
        fs::write(&path, json!({"root": root}).to_string()).unwrap();
        let file = fs::File::options().append(true).open(&path).unwrap();
        file.set_modified(now - Duration::from_secs(ago)).unwrap();
    }
    fs::write(sessions.join("broken.json"), "{").unwrap();

    let config = dir.join("config.json");
    assert_eq!(recent(&config), [dir.join("new"), dir.join("old")]);
    assert!(nowhere(Path::new("/")));
    assert!(nowhere(&Path::new(&home).canonicalize().unwrap()));
    assert!(!nowhere(&dir));
}

#[test]
fn other_tabs_are_the_window_record_but_this_pane() {
    let dir = crate::test_support::dir("session-window");
    let config = dir.join("config.json");
    assert!(other_tabs(&config, 1).is_empty(), "no record yet");
    fs::write(window_file(&config), "[").unwrap();
    assert!(other_tabs(&config, 1).is_empty(), "a broken one");

    // As kalipso.lua writes it: two windows, a project tab, a shell's and another project's.
    let record = json!([
        {"active": 1, "tabs": [
            {"pane": 1, "root": "/code/app", "unsaved": false},
            {"pane": 2, "root": "/code/site", "unsaved": true},
        ]},
        {"active": 0, "tabs": [{"pane": 5, "cwd": "/home"}]},
    ]);
    fs::write(window_file(&config), record.to_string()).unwrap();
    assert_eq!(
        other_tabs(&config, 1),
        [(Some(PathBuf::from("/code/site")), true), (None, false)]
    );
    assert_eq!(
        other_tabs(&config, 9).len(),
        3,
        "a pane it hasn't recorded yet"
    );
}

#[test]
fn window_tabs_are_those_of_the_window_with_this_pane_each_with_its_title() {
    let dir = crate::test_support::dir("session-window-tabs");
    let config = dir.join("config.json");
    assert!(window_tabs(&config, 1).is_empty(), "no record yet");
    // Titles as its tab shows them, or else from the folder: an older record has none.
    let record = json!([
        {"active": 0, "tabs": [{"pane": 9, "cwd": "/elsewhere", "title": "zsh"}]},
        {"active": 1, "tabs": [
            {"pane": 1, "root": "/code/app", "unsaved": false, "agents": "2 1 0 0"},
            {"pane": 2, "welcome": true, "title": "Kalipso"},
            {"pane": 3, "cwd": "/home/me", "title": "api"},
        ]},
    ]);
    fs::write(window_file(&config), record.to_string()).unwrap();
    let tab = |pane, title: &str, agents| WindowTab {
        pane,
        title: title.to_owned(),
        agents,
    };
    assert_eq!(
        window_tabs(&config, 3),
        [
            tab(1, "app", [2, 1, 0, 0]),
            tab(2, "Kalipso", [0; 4]),
            tab(3, "api", [0; 4]),
        ]
    );
    assert!(window_tabs(&config, 4).is_empty(), "a pane in none of them");
}

#[test]
fn interrupted_names_the_window_s_other_projects_whose_agents_were_working() {
    let dir = crate::test_support::dir("session-interrupted");
    let config = dir.join("config.json");
    let [here, site, api, docs] = ["here", "site", "api", "docs"].map(|name| dir.join(name));
    let session = |root: &Path, tabs: Value| {
        let path = file(&config, root);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let saved = json!({"root": root.to_string_lossy(), "tabs": tabs});
        fs::write(path, saved.to_string()).unwrap();
    };
    let working = json!({"kind": "claude", "session": null, "working": true});
    let idle = json!({"kind": "codex", "session": null});
    session(&here, json!([working]));
    session(&site, json!([working, idle, working]));
    session(&api, json!([working]));
    session(&docs, json!([idle]));
    assert_eq!(interrupted(&config, 1, &here), None, "no record yet");

    // This tab, a project twice, one whose kalipso-cli hasn't said yet, an idle one, a shell.
    let record = json!([{"active": 0, "tabs": [
        {"pane": 1, "root": here},
        {"pane": 2, "root": site},
        {"pane": 3, "root": site},
        {"pane": 4, "cwd": api},
        {"pane": 5, "root": docs},
        {"pane": 6, "cwd": "/"},
    ]}]);
    fs::write(window_file(&config), record.to_string()).unwrap();
    assert_eq!(
        interrupted(&config, 1, &here),
        Some(vec![("site".to_owned(), 2), ("api".to_owned(), 1)])
    );
    assert_eq!(
        interrupted(&config, 9, &here),
        None,
        "the record from before"
    );

    assert_eq!(carry_on_answer(&config), None);
    answer_carry_on(&config, true);
    assert!(carry_on_answer(&config).unwrap().0);
    answer_carry_on(&config, false);
    assert!(!carry_on_answer(&config).unwrap().0);
}

#[test]
fn a_session_is_saved_beside_the_settings_file_under_a_folder_safe_name() {
    let config = Path::new("/home/me/.config/kalipso/config.json");
    assert_eq!(
        file(config, Path::new("/code/my app")),
        Path::new("/home/me/.config/kalipso/sessions/-code-my-app.json")
    );
    assert_eq!(
        file(config, Path::new("/a/é.b")),
        Path::new("/home/me/.config/kalipso/sessions/-a---b.json"),
        "anything but ASCII letters and digits is a dash"
    );
    assert_eq!(
        window_file(config),
        Path::new("/home/me/.config/kalipso/window.json")
    );
}

#[test]
fn recent_leaves_out_records_without_a_folder_to_go_back_to() {
    let dir = crate::test_support::dir("session-recent-edges");
    let config = dir.join("config.json");
    assert!(recent(&config).is_empty(), "no sessions folder yet");
    let sessions = dir.join("sessions");
    fs::create_dir_all(dir.join("ok")).unwrap();
    fs::create_dir_all(&sessions).unwrap();
    fs::write(dir.join("a-file"), "").unwrap();
    for (name, record) in [
        ("number", json!({"root": 5})),
        ("file", json!({"root": dir.join("a-file")})),
        ("none", json!({})),
        ("array", json!([1])),
        ("ok", json!({"root": dir.join("ok")})),
    ] {
        fs::write(sessions.join(format!("{name}.json")), record.to_string()).unwrap();
    }
    fs::create_dir_all(sessions.join("folder.json")).unwrap();
    assert_eq!(recent(&config), [dir.join("ok")]);
}

#[test]
fn window_records_of_the_wrong_shape_give_what_they_can() {
    let dir = crate::test_support::dir("session-window-shapes");
    let config = dir.join("config.json");
    let one_window = json!({"tabs": [{"pane": 1, "root": "/a"}]});
    fs::write(window_file(&config), one_window.to_string()).unwrap();
    assert!(other_tabs(&config, 9).is_empty(), "not a list of windows");
    assert!(window_tabs(&config, 1).is_empty());

    let record = json!([
        {"tabs": "x"},
        {"active": 0},
        {"tabs": [
            {"pane": 1, "root": "/a", "unsaved": "yes"},
            {"pane": "2", "root": "/b", "unsaved": true},
            {"root": "/c"},
        ]},
    ]);
    fs::write(window_file(&config), record.to_string()).unwrap();
    let path = |p: &str| Some(PathBuf::from(p));
    assert_eq!(
        other_tabs(&config, 1),
        [(path("/b"), true), (path("/c"), false)],
        "a tab without a pane number is never this one"
    );
    assert_eq!(
        other_tabs(&config, 7)[0],
        (path("/a"), false),
        "only true means unsaved"
    );
    assert_eq!(
        window_tabs(&config, 1),
        [WindowTab {
            pane: 1,
            title: "a".to_owned(),
            agents: [0; 4]
        }],
        "tabs without a pane number are left out"
    );
}

#[test]
fn window_tab_titles_fall_back_to_the_folder_then_kalipso_and_agents_to_zero() {
    let dir = crate::test_support::dir("session-window-titles");
    let config = dir.join("config.json");
    let record = json!([{"tabs": [
        {"pane": 1, "root": "/code/app", "title": ""},
        {"pane": 2, "welcome": true},
        {"pane": 3, "cwd": "/"},
        {"pane": 4, "root": "/code/x", "agents": "3"},
        {"pane": 5, "cwd": "/w", "agents": "a 2 b 4 9"},
        {"pane": 6, "root": "/code/y", "cwd": "/z", "title": "named"},
        {"pane": 7, "root": "/code/r", "cwd": "/z"},
    ]}]);
    fs::write(window_file(&config), record.to_string()).unwrap();
    let tabs: Vec<(u64, String, [usize; 4])> = (window_tabs(&config, 1).into_iter())
        .map(|tab| (tab.pane, tab.title, tab.agents))
        .collect();
    let tab = |pane, title: &str, agents| (pane, title.to_owned(), agents);
    assert_eq!(
        tabs,
        [
            tab(1, "app", [0; 4]),
            tab(2, "Kalipso", [0; 4]),
            tab(3, "Kalipso", [0; 4]),
            tab(4, "x", [3, 0, 0, 0]),
            tab(5, "w", [0, 2, 0, 4]),
            tab(6, "named", [0; 4]),
            tab(7, "r", [0; 4]),
        ]
    );
}

/// A project with two files, one open at a cursor, a diff open beside them, and two terminals
/// and a Claude tab, the second terminal named. a.txt's tab and the named terminal are active.
fn open_project(name: &str) -> (PathBuf, Editor, Terminals) {
    let dir = crate::test_support::dir(&format!("session-{name}"));
    fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
    fs::write(dir.join("b.txt"), "b\n").unwrap();
    let mut editor = Editor::default();
    editor.open(&dir.join("a.txt")).unwrap();
    editor.go_to(1, |_| 2);
    editor.open_view("a diff".into(), "+x\n");
    editor.open(&dir.join("b.txt")).unwrap();
    editor.open(&dir.join("a.txt")).unwrap();
    let (tx, _rx) = std::sync::mpsc::sync_channel(64);
    let mut terms = Terminals::new(dir.clone(), tx);
    for kind in [Kind::Shell, Kind::Claude, Kind::Shell] {
        terms.new_tab(kind, None).unwrap();
    }
    terms.rename(3, "server");
    (dir, editor, terms)
}

#[test]
fn what_is_open_is_saved_with_cursors_conversations_names_and_the_active_tabs() {
    let (dir, editor, terms) = open_project("save");
    let saved = save(&dir, &editor, &terms);
    let session = saved["tabs"][1]["session"].as_str().unwrap().to_owned();
    let path = |name: &str| dir.join(name).to_string_lossy().into_owned();
    assert_eq!(
        saved,
        json!({
            "root": dir.to_string_lossy(),
            "files": [
                {"path": path("a.txt"), "line": 1, "column": 2},
                {"path": path("b.txt"), "line": 0, "column": 0},
            ],
            "file": 0,
            "tabs": [
                {"kind": "terminal", "session": null},
                {"kind": "claude", "session": session},
                {"kind": "terminal", "session": null, "name": "server"},
            ],
            "tab": 2,
        }),
        "the diff isn't a file to reopen"
    );
    assert!(
        crate::agents::claude::is_id(&session),
        "Claude's tab has its conversation: {session}"
    );
}

#[test]
fn a_saved_session_reopens_its_files_and_tabs_as_they_were() {
    let (dir, editor, terms) = open_project("round-trip");
    let saved = save(&dir, &editor, &terms);
    let mut again = Editor::default();
    let (tx, _rx) = std::sync::mpsc::sync_channel(64);
    let mut tabs = Terminals::new(dir.clone(), tx);
    assert_eq!(restore(&saved, &dir, &mut again, &mut tabs), None);
    assert_eq!(again.saved(), editor.saved());
    assert_eq!(
        tabs.saved(),
        terms.saved(),
        "kinds, conversation, name and the active one"
    );
    assert_eq!(
        save(&dir, &again, &tabs),
        saved,
        "saving it again changes nothing"
    );
}

#[test]
fn another_folders_session_or_its_broken_parts_reopen_nothing() {
    let dir = crate::test_support::dir("session-broken");
    fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
    let a = dir.join("a.txt").to_string_lossy().into_owned();
    let fresh = || {
        let (tx, _rx) = std::sync::mpsc::sync_channel(64);
        (Editor::default(), Terminals::new(dir.clone(), tx))
    };

    let elsewhere = json!({"root": "/somewhere/else", "files": [{"path": a, "line": 0, "column": 0}],
        "tabs": [{"kind": "terminal"}]});
    let (mut editor, mut terms) = fresh();
    assert_eq!(restore(&elsewhere, &dir, &mut editor, &mut terms), None);
    assert!(
        editor.docs.is_empty() && terms.tabs.is_empty(),
        "a folder whose name came out the same"
    );

    let old = json!({"root": dir.to_string_lossy()});
    let (mut editor, mut terms) = fresh();
    assert_eq!(restore(&old, &dir, &mut editor, &mut terms), None);
    assert!(
        editor.docs.is_empty() && terms.tabs.is_empty(),
        "a record with nothing open"
    );

    let odd = json!({
        "root": dir.to_string_lossy(),
        "files": [{"path": a}, {"path": a, "line": 1, "column": 0}, {"line": 0, "column": 0}, "x"],
        "file": 99,
        "tabs": [{"kind": "nope"}, {"kind": "terminal", "name": 5}, "x"],
        "tab": "first",
    });
    let (mut editor, mut terms) = fresh();
    assert_eq!(restore(&odd, &dir, &mut editor, &mut terms), None);
    assert_eq!(
        editor.saved(),
        (vec![(dir.join("a.txt"), Pos { line: 1, col: 0 })], 0),
        "only the file with a path and a cursor"
    );
    assert_eq!(
        terms.saved(),
        (vec![(Kind::Shell, None, None, false)], 0),
        "only a kind it knows, and a name only if it is text"
    );
}
