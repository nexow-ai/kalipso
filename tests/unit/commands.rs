//! Unit tests for `src/ui/commands.rs`. Compiled as its `tests` module through the `#[path]` there, so
//! they reach private items.

use super::*;

#[test]
fn every_button_runs_a_command_and_names_are_unique() {
    for (label, name) in FOOTER {
        assert!(named(name).is_some(), "{label}: {name}");
    }
    let mut names: Vec<&str> = COMMANDS.iter().map(|command| command.name).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), COMMANDS.len());
}

#[test]
fn the_keys_page_has_every_command_s_keys() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/docs/keys.md");
    let page = std::fs::read_to_string(path).unwrap();
    // Sequences like "Alt+T 1" are written out in words there.
    for command in COMMANDS
        .iter()
        .filter(|c| !c.keys.is_empty() && !c.keys.contains(' '))
    {
        let keys = match command.keys.chars().count() {
            1 => format!("`{}`", command.keys),
            _ => command.keys.to_owned(),
        };
        assert!(
            page.contains(&keys),
            "docs/keys.md lacks {keys}: {}",
            command.name
        );
    }
}

/// The keys a label like "Ctrl+Alt+→" or "Alt+T 1" names, one chord per word, as the commands
/// press them: a letter with Shift is its capital, and "Alt+1…9" presses the first of them.
fn parse_keys(label: &str) -> Vec<(KeyCode, KeyModifiers)> {
    label
        .split(' ')
        .map(|chord| {
            let mut parts: Vec<&str> = chord.split('+').collect();
            // "Alt+-" splits into "Alt" and "-"; "Alt++" never happens.
            let key = parts.pop().unwrap();
            let mut modifiers = KeyModifiers::NONE;
            for part in parts {
                modifiers |= match part {
                    "Ctrl" => KeyModifiers::CONTROL,
                    "Alt" => KeyModifiers::ALT,
                    "Shift" => KeyModifiers::SHIFT,
                    other => panic!("{label}: no modifier {other}"),
                };
            }
            let code = match key {
                "→" => KeyCode::Right,
                "←" => KeyCode::Left,
                "↑" => KeyCode::Up,
                "↓" => KeyCode::Down,
                "PgUp" => KeyCode::PageUp,
                "PgDn" => KeyCode::PageDown,
                "Home" => KeyCode::Home,
                "End" => KeyCode::End,
                "Delete" => KeyCode::Delete,
                "Enter" => KeyCode::Enter,
                "Tab" => KeyCode::Tab,
                "Space" => KeyCode::Char(' '),
                "1…9" => KeyCode::Char('1'),
                f if f.len() > 1 && f.starts_with('F') => KeyCode::F(f[1..].parse().unwrap()),
                c if c.chars().count() == 1 => {
                    let c = c.chars().next().unwrap();
                    // Alt+T presses Alt and t; Alt+Shift+T presses Alt, Shift and T.
                    let chord = modifiers != KeyModifiers::NONE;
                    match chord && !modifiers.contains(KeyModifiers::SHIFT) {
                        true => KeyCode::Char(c.to_ascii_lowercase()),
                        false => KeyCode::Char(c),
                    }
                }
                other => panic!("{label}: no key {other}"),
            };
            (code, modifiers)
        })
        .collect()
}

#[test]
fn every_command_presses_the_keys_its_label_names() {
    for command in COMMANDS {
        if let Action::Keys(press) = command.action {
            assert!(!press.is_empty(), "{} presses nothing", command.name);
            assert_eq!(
                parse_keys(command.keys),
                press,
                "{}: its label says {}",
                command.name,
                command.keys
            );
        }
    }
    // The parser itself: chords, sequences and capitals.
    assert_eq!(
        parse_keys("Ctrl+Alt+→"),
        [(KeyCode::Right, KeyModifiers::CONTROL | KeyModifiers::ALT)]
    );
    assert_eq!(
        parse_keys("Alt+T 2"),
        [
            (KeyCode::Char('t'), KeyModifiers::ALT),
            (KeyCode::Char('2'), KeyModifiers::NONE)
        ]
    );
    assert_eq!(
        parse_keys("N"),
        [(KeyCode::Char('N'), KeyModifiers::NONE)],
        "a capital on its own is the capital"
    );
}

#[test]
fn rows_put_the_keys_after_two_spaces_and_split_back_into_label_and_keys() {
    assert_eq!(row("Save", "Ctrl+S"), "Save  Ctrl+S");
    assert_eq!(row("Quit", ""), "Quit", "no keys, no spaces");
    assert_eq!(split_row("Save  Ctrl+S"), Some(("Save", "Ctrl+S")));
    assert_eq!(split_row("Quit"), None, "a row with no keys");
    assert_eq!(split_row("Save  "), None, "empty keys are none");
    assert_eq!(
        split_row("Save   Ctrl+S"),
        Some(("Save", "Ctrl+S")),
        "more spaces still split at the last two, and the label loses the rest"
    );
    assert_eq!(
        split_row("A  B  C"),
        Some(("A  B", "C")),
        "only the last gap holds keys"
    );
    for command in COMMANDS {
        let item = command.item();
        match command.keys {
            "" => assert_eq!(split_row(&item), None, "{item}"),
            keys => assert_eq!(split_row(&item), Some((command.name, keys)), "{item}"),
        }
    }
}

#[test]
fn each_footer_popover_has_the_command_that_opens_it() {
    use Popover::*;
    for kind in [
        Project, Keys, Claude, Skills, Git, Layout, Theme, Stats, Markets, Kalipso,
    ] {
        let command = popover_command(kind);
        assert!(matches!(command.action, Action::Popover(k) if k == kind));
        assert_eq!(command.keys, "", "{}: popovers have no keys", command.name);
        assert!(named(command.name).is_some());
    }
    assert!(named("No such command").is_none());
    assert_eq!(named("Quit").map(|c| c.keys), Some("Ctrl+Q"));
}

#[test]
fn menus_and_lists_of_keys_show_keycaps_but_settings_popovers_do_not() {
    use Popover::*;
    let with_keys = [
        Project, Keys, Claude, Git, Layout, Files, Actions, Tab, ProjectTab,
    ];
    let without = [Skills, Theme, Stats, Markets, Kalipso];
    assert!(with_keys.iter().all(|p| p.shows_keys()));
    assert!(without.iter().all(|p| !p.shows_keys()));
}

#[test]
fn the_kalipso_window_knows_every_command_it_is_asked_to_run() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/desktop/kalipso.lua");
    let lua = std::fs::read_to_string(path).unwrap();
    let mut asked = 0;
    for command in COMMANDS {
        if let Action::Window(what) = command.action {
            asked += 1;
            // kalipso.lua reads the first word, then a side for splits.
            let (verb, side) = what.split_once(' ').unwrap_or((what, ""));
            let handled = lua.contains(&format!("what == '{verb}'"))
                || lua.contains(&format!("function tabs.{verb}("));
            assert!(handled, "kalipso.lua doesn't do {what}: {}", command.name);
            if !side.is_empty() {
                assert!(
                    ["Up", "Down", "Left", "Right"].contains(&side),
                    "{what}: WezTerm splits Up, Down, Left or Right"
                );
            }
        }
    }
    assert!(asked >= 10, "the window commands are still in the list");
}

#[test]
fn commands_in_a_place_name_it_and_labels_stay_short() {
    for command in COMMANDS {
        let prefix = match command.place {
            Place::Left(0) => Some("Files: "),
            Place::Left(CHANGES) => Some("Changes: "),
            Place::Left(HISTORY) => Some("History: "),
            _ => None,
        };
        if let Some(prefix) = prefix {
            assert!(command.name.starts_with(prefix), "{}", command.name);
        }
        // The F1 list is about 70 columns wide.
        assert!(command.item().chars().count() <= 70, "{}", command.item());
    }
}
