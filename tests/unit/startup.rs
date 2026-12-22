//! Unit tests for `src/main.rs`: that what it tells the terminal matches what the Kalipso
//! window's `desktop/kalipso.lua` reads. Compiled as its `tests` module through the `#[path]`
//! there, so they reach private items.

use super::*;
use std::fs;
use std::path::Path;

fn lua() -> String {
    fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/desktop/kalipso.lua")).unwrap()
}

/// Every Rust file under `dir`, with its text.
fn sources(dir: &Path, out: &mut Vec<(PathBuf, String)>) {
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push((path.clone(), fs::read_to_string(&path).unwrap()));
        }
    }
}

#[test]
fn it_tells_the_terminal_kalipso_runs_and_clears_the_tab_record_on_the_way_out() {
    assert_eq!(USER_VAR_SET, theme::user_var("KALIPSO", "1"));
    for name in [
        "KALIPSO",
        "KALIPSO_ROOT",
        "KALIPSO_UNSAVED",
        "KALIPSO_AGENTS",
        "KALIPSO_TABS",
    ] {
        let cleared = format!("\x1b]1337;SetUserVar={name}=\x07");
        assert!(USER_VAR_CLEAR.contains(&cleared), "{name} is left set");
    }
    // The title stack: push, then pop the same slot.
    assert_eq!((TITLE_PUSH, TITLE_POP), ("\x1b[22;0t", "\x1b[23;0t"));
}

#[test]
fn the_window_reads_every_user_var_kalipso_cli_sets() {
    let lua = lua();
    let mut files = Vec::new();
    sources(
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")),
        &mut files,
    );
    let mut names = Vec::new();
    for (_, text) in &files {
        for (at, _) in text.match_indices("user_var(\"") {
            let rest = &text[at + "user_var(\"".len()..];
            let name = &rest[..rest.find('"').unwrap()];
            names.push(name.to_owned());
        }
    }
    names.sort();
    names.dedup();
    assert!(names.len() >= 8, "found {names:?}");
    for name in &names {
        assert!(
            lua.contains(name.as_str()),
            "kalipso.lua never reads {name}"
        );
    }
    // And the ones main.rs sets and clears by hand.
    for name in [
        "KALIPSO_ROOT",
        "KALIPSO_UNSAVED",
        "KALIPSO_AGENTS",
        "KALIPSO_TABS",
    ] {
        assert!(lua.contains(name), "kalipso.lua never reads {name}");
    }
}

#[test]
fn the_window_sets_the_variables_kalipso_cli_starts_by() {
    let lua = lua();
    for var in [FRESH_VAR, welcome::VAR, "KALIPSO_APP"] {
        // KALIPSO_APP comes from the desktop program, which starts the window.
        let desktop =
            fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/desktop/src/main.rs"))
                .unwrap();
        assert!(
            lua.contains(var) || desktop.contains(var),
            "nothing sets {var} for kalipso-cli"
        );
    }
}
