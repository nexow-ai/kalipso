//! Unit tests for `src/panes/files.rs`. Compiled as its `tests` module through the `#[path]` there, so
//! they reach private items.

use super::*;

fn temp_dir(name: &str) -> PathBuf {
    crate::test_support::dir(&format!("files-{name}"))
}

fn names(tree: &FileTree) -> Vec<&str> {
    tree.rows.iter().map(|row| row.name.as_str()).collect()
}

fn press(tree: &mut FileTree, code: KeyCode) -> FilesCmd {
    tree.on_key(KeyEvent::new(code, KeyModifiers::NONE))
}

#[test]
fn tree_lists_folders_first_and_dims_ignored_files_until_hidden() {
    let dir = temp_dir("list");
    fs::create_dir(dir.join("src")).unwrap();
    fs::create_dir(dir.join("target")).unwrap();
    fs::write(dir.join("src/main.rs"), "").unwrap();
    fs::write(dir.join("zeta.txt"), "").unwrap();
    fs::write(dir.join(".gitignore"), "target\n").unwrap();
    fs::write(dir.join("Alpha.txt"), "").unwrap();

    fs::create_dir(dir.join(".git")).unwrap();
    fs::create_dir(dir.join("target/debug")).unwrap();

    let mut tree = FileTree::new(dir.clone());
    assert_eq!(
        names(&tree),
        ["src", "target", ".gitignore", "Alpha.txt", "zeta.txt"],
        ".git stays out"
    );
    let ignored: Vec<bool> = tree.rows.iter().map(|row| row.ignored).collect();
    assert_eq!(ignored, [false, true, false, false, false]);

    press(&mut tree, KeyCode::Down);
    press(&mut tree, KeyCode::Char('l'));
    assert_eq!(names(&tree)[2], "debug");
    assert!(tree.rows[2].ignored, "inside an ignored folder");
    press(&mut tree, KeyCode::Char('h'));
    press(&mut tree, KeyCode::Char('k'));

    press(&mut tree, KeyCode::Right);
    assert_eq!(names(&tree)[..3], ["src", "main.rs", "target"]);
    press(&mut tree, KeyCode::Char('j'));
    assert!(
        matches!(press(&mut tree, KeyCode::Enter), FilesCmd::Open(p) if p.ends_with("src/main.rs"))
    );
    press(&mut tree, KeyCode::Left);
    assert_eq!(tree.selected, 0, "Left jumps to the parent folder");
    press(&mut tree, KeyCode::Left);
    assert_eq!(names(&tree)[..2], ["src", "target"]);

    press(&mut tree, KeyCode::Char('.'));
    assert_eq!(names(&tree), ["src", "Alpha.txt", "zeta.txt"]);
}

#[test]
fn check_disk_notices_new_files_in_expanded_folders_and_keeps_selection() {
    let dir = temp_dir("watch");
    fs::create_dir(dir.join("sub")).unwrap();
    fs::write(dir.join("b.txt"), "").unwrap();
    let mut tree = FileTree::new(dir.clone());
    press(&mut tree, KeyCode::Down);
    assert_eq!(tree.rows[tree.selected].name, "b.txt");
    assert!(!tree.check_disk());

    // Directory mtimes can have coarse resolution, so age the recorded time first.
    tree.seen.insert(dir.clone(), Some(SystemTime::UNIX_EPOCH));
    fs::write(dir.join("a.txt"), "").unwrap();
    assert!(tree.check_disk());
    assert_eq!(names(&tree), ["sub", "a.txt", "b.txt"]);
    assert_eq!(
        tree.rows[tree.selected].name, "b.txt",
        "selection follows the path"
    );
}

#[test]
fn the_wheel_scrolls_past_the_selection_and_keys_bring_it_back() {
    use ratatui::{Terminal, backend::TestBackend};
    let dir = temp_dir("wheel");
    for i in 0..20 {
        fs::write(dir.join(format!("file-with-a-long-name-{i:02}.txt")), "").unwrap();
    }
    let mut tree = FileTree::new(dir.clone());
    let mut terminal = Terminal::new(TestBackend::new(16, 6)).unwrap();
    let mut draw = |tree: &mut FileTree| {
        let area = Rect::new(0, 0, 15, 5);
        terminal.draw(|frame| tree.draw(frame, area, true)).unwrap();
        let buffer = terminal.backend().buffer();
        let row = |y| (0..16).map(|x| buffer[(x, y)].symbol()).collect::<String>();
        (row(0), row(4))
    };
    draw(&mut tree);
    let wheel = MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: 0,
        row: 0,
        modifiers: KeyModifiers::NONE,
    };
    for _ in 0..10 {
        tree.on_mouse(wheel);
    }
    let (top, bottom) = draw(&mut tree);
    assert_eq!(top, "  file-with-a…  ", "names are cut to fit");
    assert_eq!(bottom, "  file-with-a… ┃", "the thumb reaches the bottom");
    assert_eq!(tree.top, 15, "stops at the end");
    press(&mut tree, KeyCode::Down);
    draw(&mut tree);
    assert_eq!(tree.top, 1, "a key scrolls back to the selection");
}

#[test]
fn all_files_finds_nested_and_dot_files_but_not_ignored_ones() {
    let dir = temp_dir("all");
    fs::create_dir_all(dir.join("src/deep")).unwrap();
    fs::create_dir_all(dir.join(".github")).unwrap();
    fs::create_dir_all(dir.join(".git")).unwrap();
    fs::create_dir_all(dir.join("target")).unwrap();
    fs::write(dir.join(".gitignore"), "target\n").unwrap();
    fs::write(dir.join("src/deep/a.rs"), "").unwrap();
    fs::write(dir.join(".github/ci.yml"), "").unwrap();
    fs::write(dir.join(".git/config"), "").unwrap();
    fs::write(dir.join("target/out"), "").unwrap();
    assert_eq!(
        all_files(&dir),
        [".github/ci.yml", ".gitignore", "src/deep/a.rs"]
    );
}

#[test]
fn safe_join_refuses_paths_that_leave_the_base() {
    let base = Path::new("/project");
    assert_eq!(
        safe_join(base, "a/b.txt").unwrap(),
        Path::new("/project/a/b.txt")
    );
    for bad in ["", "  ", "/etc/passwd", "../x", "a/../../x", "a/./b/.."] {
        assert!(safe_join(base, bad).is_err(), "{bad}");
    }
}

#[test]
fn deleting_a_symlink_keeps_its_target() {
    let dir = temp_dir("delete");
    let target = dir.join("target");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("keep.txt"), "").unwrap();
    let link = dir.join("link");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    delete(&link).unwrap();
    assert!(!link.exists());
    assert!(target.join("keep.txt").exists());
    assert_eq!(count_inside(&target), 1);
    delete(&target).unwrap();
    assert!(!target.exists());
}

fn names_of(paths: &[PathBuf]) -> Vec<String> {
    let name = |path: &PathBuf| path.file_name().unwrap().to_string_lossy().into_owned();
    paths.iter().map(name).collect()
}

#[test]
fn space_shift_and_ctrl_a_pick_the_rows_commands_act_on() {
    let dir = temp_dir("pick");
    for name in ["a", "b", "c", "d"] {
        fs::write(dir.join(name), "").unwrap();
    }
    let mut tree = FileTree::new(dir.clone());
    assert_eq!(
        names_of(&tree.targets()),
        ["a"],
        "the cursor's row by default"
    );
    press(&mut tree, KeyCode::Char(' '));
    assert_eq!(tree.selected, 1, "Space moves on");
    press(&mut tree, KeyCode::Char(' '));
    press(&mut tree, KeyCode::Up);
    assert_eq!(
        names_of(&tree.targets()),
        ["a", "b"],
        "moving keeps the picks"
    );
    tree.on_key(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT));
    tree.on_key(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT));
    assert_eq!(names_of(&tree.targets()), ["a", "b", "c", "d"]);
    press(&mut tree, KeyCode::Esc);
    assert_eq!(names_of(&tree.targets()), ["d"]);
    tree.on_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
    assert!(matches!(
        tree.on_key(KeyEvent::new(KeyCode::Delete, KeyModifiers::SHIFT)),
        FilesCmd::Delete { paths, trash: false } if paths.len() == 4
    ));
    assert!(matches!(
        press(&mut tree, KeyCode::Char('d')),
        FilesCmd::Delete { trash: true, .. }
    ));
}

#[test]
fn a_click_opens_on_release_a_drag_moves_onto_a_folder_and_a_right_click_asks_for_the_menu() {
    use MouseButton::{Left, Right};
    use MouseEventKind::{Down, Drag, Up};
    let dir = temp_dir("drag");
    fs::create_dir(dir.join("sub")).unwrap();
    fs::write(dir.join("sub/inner.txt"), "").unwrap();
    fs::write(dir.join("a.txt"), "").unwrap();
    fs::write(dir.join("b.txt"), "").unwrap();
    let mut tree = FileTree::new(dir.clone());
    tree.area = Rect::new(0, 0, 20, 10);
    let mouse = |tree: &mut FileTree, kind, row, modifiers| {
        tree.on_mouse(MouseEvent {
            kind,
            column: 3,
            row,
            modifiers,
        })
    };
    let plain = KeyModifiers::NONE;
    assert!(matches!(
        mouse(&mut tree, Down(Left), 1, plain),
        FilesCmd::None
    ));
    assert!(
        matches!(mouse(&mut tree, Up(Left), 1, plain), FilesCmd::Open(p) if p.ends_with("a.txt"))
    );

    mouse(&mut tree, Down(Left), 1, plain);
    mouse(&mut tree, Drag(Left), 0, plain);
    assert_eq!(tree.drop.as_deref(), Some(dir.join("sub").as_path()));
    let FilesCmd::Move(paths, to) = mouse(&mut tree, Up(Left), 0, plain) else {
        panic!("a drop onto a folder moves into it");
    };
    assert_eq!(
        (names_of(&paths), to),
        (vec!["a.txt".to_owned()], dir.join("sub"))
    );

    mouse(&mut tree, Down(Left), 1, plain);
    mouse(&mut tree, Drag(Left), 2, plain);
    assert!(
        matches!(mouse(&mut tree, Up(Left), 2, plain), FilesCmd::None),
        "dropped where it already is"
    );

    mouse(&mut tree, Down(Left), 0, plain);
    mouse(&mut tree, Drag(Left), 1, plain);
    assert!(
        matches!(mouse(&mut tree, Up(Left), 0, plain), FilesCmd::None),
        "not into itself"
    );

    mouse(&mut tree, Down(Left), 1, plain);
    mouse(&mut tree, Up(Left), 1, plain);
    mouse(&mut tree, Down(Left), 2, KeyModifiers::CONTROL);
    assert_eq!(names_of(&tree.targets()), ["a.txt", "b.txt"]);
    mouse(&mut tree, Down(Left), 1, plain);
    mouse(&mut tree, Drag(Left), 0, plain);
    let FilesCmd::Move(paths, _) = mouse(&mut tree, Up(Left), 0, plain) else {
        panic!("dragging a picked row takes them all");
    };
    assert_eq!(names_of(&paths), ["a.txt", "b.txt"]);

    assert!(matches!(
        mouse(&mut tree, Down(Right), 6, plain),
        FilesCmd::Menu(3, 6)
    ));
    assert!(
        tree.targets().is_empty(),
        "below the rows, nothing is selected"
    );
    assert_eq!(tree.target_dir(), dir, "so new files go to the root");

    press(&mut tree, KeyCode::Home);
    press(&mut tree, KeyCode::Right);
    press(&mut tree, KeyCode::Down);
    assert_eq!(names(&tree), ["sub", "inner.txt", "a.txt", "b.txt"]);
    press(&mut tree, KeyCode::Char('C'));
    assert_eq!(names(&tree), ["sub", "a.txt", "b.txt"]);
    assert_eq!(tree.selected, 0, "the cursor goes to the folder it was in");
}

#[test]
fn paste_copies_beside_or_into_folders_and_moves_without_replacing_anything() {
    let dir = temp_dir("paste");
    fs::create_dir_all(dir.join("src/deep")).unwrap();
    fs::write(dir.join("src/deep/x.rs"), "x").unwrap();
    fs::write(dir.join("a.txt"), "a").unwrap();
    let mut done = Vec::new();
    paste(&[dir.join("a.txt")], &dir, false, &mut done).unwrap();
    paste(&[dir.join("a.txt")], &dir, false, &mut done).unwrap();
    let made: Vec<PathBuf> = done.iter().map(|(_, new)| new.clone()).collect();
    assert_eq!(made, [dir.join("a copy.txt"), dir.join("a copy 2.txt")]);

    paste(&[dir.join("src")], &dir.join("src"), false, &mut done).unwrap();
    assert_eq!(
        fs::read_to_string(dir.join("src copy/deep/x.rs")).unwrap(),
        "x",
        "onto itself, a folder is copied beside it, with everything inside"
    );
    let inside = paste(&[dir.join("src")], &dir.join("src/deep"), false, &mut done);
    assert!(inside.unwrap_err().contains("inside itself"));

    done.clear();
    paste(&[dir.join("a.txt")], &dir.join("src"), true, &mut done).unwrap();
    assert_eq!(done, [(dir.join("a.txt"), dir.join("src/a.txt"))]);
    fs::write(dir.join("a.txt"), "new").unwrap();
    let taken = paste(&[dir.join("a.txt")], &dir.join("src"), true, &mut done);
    assert!(taken.unwrap_err().contains("already there"));
    assert_eq!(fs::read_to_string(dir.join("src/a.txt")).unwrap(), "a");
    assert!(dir.join("a.txt").exists());

    fs::create_dir(dir.join("v1.2")).unwrap();
    fs::write(dir.join(".env"), "").unwrap();
    assert_eq!(
        free_name(&dir, OsStr::new("v1.2"), true),
        dir.join("v1.2 copy")
    );
    assert_eq!(
        free_name(&dir, OsStr::new(".env"), false),
        dir.join(".env copy")
    );
}

#[test]
fn dragging_at_or_past_the_edge_scrolls_the_rows() {
    use MouseButton::Left;
    use MouseEventKind::{Down, Drag, Up};
    fn mouse(tree: &mut FileTree, kind: MouseEventKind, row: u16) -> FilesCmd {
        let modifiers = KeyModifiers::NONE;
        let column = 3;
        tree.on_mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers,
        })
    }
    let dir = temp_dir("edge");
    fs::create_dir(dir.join("sub")).unwrap();
    for i in 0..20 {
        fs::write(dir.join(format!("f{i:02}")), "").unwrap();
    }
    let mut tree = FileTree::new(dir.clone());
    tree.area = Rect::new(0, 2, 20, 5);
    mouse(&mut tree, Down(Left), 3);
    mouse(&mut tree, Drag(Left), 4);
    assert_eq!(tree.top, 0, "the middle doesn't scroll");
    mouse(&mut tree, Drag(Left), 6);
    mouse(&mut tree, Drag(Left), 7);
    assert_eq!(tree.top, 2, "the bottom row and below it scroll down");
    mouse(&mut tree, Drag(Left), 1);
    assert_eq!(tree.top, 1, "above the rows scrolls up");
    mouse(&mut tree, Drag(Left), 2);
    assert_eq!(tree.top, 0);
    let FilesCmd::Move(paths, to) = mouse(&mut tree, Up(Left), 2) else {
        panic!("scrolled back to the top, the drop lands on sub");
    };
    assert_eq!(
        (names_of(&paths), to),
        (vec!["f00".to_owned()], dir.join("sub"))
    );
}

#[test]
fn a_double_click_on_a_file_renames_it_and_on_a_folder_opens_and_closes_it() {
    use MouseButton::Left;
    use MouseEventKind::{Down, Up};
    let dir = temp_dir("double");
    fs::create_dir(dir.join("sub")).unwrap();
    fs::write(dir.join("sub/inner.txt"), "").unwrap();
    fs::write(dir.join("a.txt"), "").unwrap();
    let mut tree = FileTree::new(dir.clone());
    tree.area = Rect::new(0, 0, 20, 10);
    let click = |tree: &mut FileTree, row| {
        let at = |kind| MouseEvent {
            kind,
            column: 3,
            row,
            modifiers: KeyModifiers::NONE,
        };
        tree.on_mouse(at(Down(Left)));
        tree.on_mouse(at(Up(Left)))
    };
    assert!(matches!(click(&mut tree, 1), FilesCmd::Open(p) if p.ends_with("a.txt")));
    assert!(matches!(click(&mut tree, 1), FilesCmd::Rename(p) if p.ends_with("a.txt")));
    assert!(
        matches!(click(&mut tree, 1), FilesCmd::Open(_)),
        "a third click starts over"
    );
    click(&mut tree, 0);
    click(&mut tree, 0);
    assert_eq!(tree.rows.len(), 2, "sub opened and closed again");
}

/// A command as words, its paths relative to `root`, to compare whole.
fn said(cmd: FilesCmd, root: &Path) -> String {
    let rel = |path: &PathBuf| match path.strip_prefix(root) {
        Ok(path) if path.as_os_str().is_empty() => ".".to_owned(),
        Ok(path) => path.display().to_string(),
        Err(_) => path.display().to_string(),
    };
    let all = |paths: &[PathBuf]| paths.iter().map(rel).collect::<Vec<_>>().join(" ");
    match cmd {
        FilesCmd::None => "nothing".to_owned(),
        FilesCmd::Open(path) => format!("open {}", rel(&path)),
        FilesCmd::NewFile(dir) => format!("new file in {}", rel(&dir)),
        FilesCmd::NewDir(dir) => format!("new folder in {}", rel(&dir)),
        FilesCmd::Rename(path) => format!("rename {}", rel(&path)),
        FilesCmd::Delete { paths, trash: true } => format!("trash {}", all(&paths)),
        FilesCmd::Delete {
            paths,
            trash: false,
        } => format!("delete {}", all(&paths)),
        FilesCmd::Paste { sources, cut, dir } => {
            let how = if cut { "move" } else { "copy" };
            format!("{how} {} into {}", all(&sources), rel(&dir))
        }
        FilesCmd::Duplicate(paths) => format!("duplicate {}", all(&paths)),
        FilesCmd::Move(paths, dir) => format!("drop {} into {}", all(&paths), rel(&dir)),
        FilesCmd::CopyPath { paths, absolute } => {
            let how = if absolute { "absolute" } else { "relative" };
            format!("copy the {how} path of {}", all(&paths))
        }
        FilesCmd::Reveal(dir) => format!("reveal {}", rel(&dir)),
        FilesCmd::Terminal(dir) => format!("terminal in {}", rel(&dir)),
        FilesCmd::Menu(column, row) => format!("menu at {column},{row}"),
        FilesCmd::Message(text) => text,
    }
}

/// The text of a line, without its styles.
fn text(line: &Line) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

fn touch(dir: &Path, names: &[&str]) {
    for name in names {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, name).unwrap();
    }
}

fn click(kind: MouseEventKind, row: u16, modifiers: KeyModifiers) -> MouseEvent {
    MouseEvent {
        kind,
        column: 3,
        row,
        modifiers,
    }
}

#[test]
fn fit_cuts_to_the_width_in_columns_with_an_ellipsis() {
    assert_eq!(fit("abc", 3), "abc");
    assert_eq!(fit("abcd", 3), "ab…");
    assert_eq!(fit("abc", 1), "…");
    assert_eq!(fit("abc", 0), "", "no room even for the ellipsis");
    assert_eq!(fit("", 0), "");
    assert_eq!(fit("日本語", 6), "日本語");
    assert_eq!(fit("日本語", 5), "日本…");
    assert_eq!(
        fit("日本語", 4),
        "日…",
        "a wide character that doesn't fit whole is left out"
    );
}

#[test]
fn spread_puts_the_right_part_at_the_edge_and_cuts_the_left_to_fit() {
    let bold = Style::new().add_modifier(Modifier::BOLD);
    let left = || vec![Span::styled("alpha", bold), Span::raw(" beta")];
    let right = || vec![Span::raw("+1"), Span::raw(" M")];
    assert_eq!(text(&spread(left(), right(), 20)), "alpha beta      +1 M");
    assert_eq!(
        text(&spread(left(), right(), 12)),
        "alpha … +1 M",
        "the span that overflows is cut"
    );
    let cut = spread(left(), right(), 9);
    assert_eq!(text(&cut), "alp… +1 M", "and those after it dropped");
    assert_eq!(cut.spans[0].style, bold, "a cut span keeps its style");
    assert_eq!(
        text(&spread(left(), right(), 6)),
        "  +1 M",
        "an ellipsis alone is left out"
    );
    assert_eq!(
        text(&spread(left(), right(), 0)),
        "alpha beta +1 M",
        "0 is no limit"
    );
}

#[test]
fn counts_show_only_the_lines_there_are() {
    let shown = |lines| -> Vec<(String, Option<Color>)> {
        (counts(lines).into_iter())
            .map(|span| (span.content.into_owned(), span.style.fg))
            .collect()
    };
    assert!(shown(None).is_empty());
    assert!(shown(Some((0, 0))).is_empty());
    let green = |text: &str| (text.to_owned(), Some(Color::Green));
    let red = |text: &str| (text.to_owned(), Some(Color::Red));
    assert_eq!(shown(Some((3, 0))), [green("+3")]);
    assert_eq!(shown(Some((0, 2))), [red("-2")]);
    assert_eq!(
        shown(Some((3, 2))),
        [green("+3"), (" ".to_owned(), None), red("-2")]
    );
}

#[test]
fn a_change_line_shows_the_name_its_folder_and_counts_with_the_letter_at_the_edge() {
    let line = change_line("src/a.rs", 'M', Some((1, 2)), Some(true), 30);
    assert_eq!(text(&line), format!("● a.rs src{}+1 -2 M", " ".repeat(13)));
    assert_eq!(line.spans.last().unwrap().style.fg, Some(Color::Yellow));
    let gone = change_line("gone.txt", 'D', None, None, 20);
    assert_eq!(text(&gone), format!("gone.txt{}D", " ".repeat(11)));
    let dim = Style::new().fg(Color::DarkGray);
    assert_eq!(
        gone.spans[0].style,
        dim.add_modifier(Modifier::CROSSED_OUT),
        "struck out"
    );
    assert_eq!(gone.spans.last().unwrap().style.fg, Some(Color::Red));
    let unchosen = change_line("docs/x/y.md", 'A', None, Some(false), 0);
    assert_eq!(text(&unchosen), "○ y.md docs/x A");
    assert_eq!(unchosen.spans[0].style, dim);
}

#[test]
fn each_status_letter_has_its_color() {
    let colors = ['A', 'U', 'C', 'D', 'R', '!', 'M', '?'].map(letter_color);
    use Color::{Cyan, Green, Magenta, Red, Yellow};
    assert_eq!(
        colors,
        [Green, Green, Green, Red, Cyan, Magenta, Yellow, Yellow]
    );
}

#[test]
fn a_section_line_is_its_title_and_count_then_a_rule_to_the_edge() {
    let line = section_line("Staged", 3, 20);
    assert_eq!(text(&line), format!("Staged 3 {}", "─".repeat(11)));
    assert_eq!(line.width(), 20);
    let bold_gray = Style::new().fg(Color::Gray).add_modifier(Modifier::BOLD);
    assert_eq!(line.spans[0].style, bold_gray);
    assert_eq!(
        text(&section_line("Long title", 12, 5)),
        "Long title 12 ",
        "no room, no rule"
    );
}

#[test]
fn short_age_keeps_the_first_number_and_its_unit() {
    let ages = [
        ("5 seconds ago", "5s"),
        ("2 minutes ago", "2m"),
        ("3 hours ago", "3h"),
        ("1 day ago", "1d"),
        ("3 weeks ago", "3w"),
        ("4 months ago", "4mo"),
        ("1 year, 2 months ago", "1y"),
        ("now", "now"),
        ("3 fortnights ago", "3 fortnights ago"),
    ];
    for (age, short) in ages {
        assert_eq!(short_age(age), short, "{age}");
    }
}

#[test]
fn icons_go_by_folder_name_then_file_name_then_extension() {
    let glyph = |name: &str, is_dir, open| icon(name, is_dir, open).0;
    assert_eq!(glyph("src", true, false), "\u{e5ff}");
    assert_eq!(glyph("src", true, true), "\u{e5fe}");
    assert_eq!(glyph(".github", true, true), "\u{e5fd}", "open or not");
    assert_eq!(icon("Dockerfile", false, false), ("\u{e650}", Color::Blue));
    assert_eq!(icon("Makefile", false, false), ("\u{e673}", Color::Gray));
    assert_eq!(icon(".gitignore", false, false), ("\u{e702}", Color::Red));
    assert_eq!(
        icon("LICENSE.md", false, false),
        ("\u{e60a}", Color::Yellow),
        "before .md"
    );
    assert_eq!(
        icon(".env.local", false, false),
        ("\u{e615}", Color::Yellow)
    );
    assert_eq!(
        icon("MAIN.RS", false, false),
        ("\u{e7a8}", Color::Red),
        "any case"
    );
    assert_eq!(
        icon("archive.tar.gz", false, false),
        ("\u{e6aa}", Color::Yellow)
    );
    assert_eq!(icon("Cargo.lock", false, false), ("\u{e672}", Color::Gray));
    assert_eq!(
        icon("README", false, false),
        ("\u{e612}", Color::Gray),
        "no extension"
    );
    assert!(
        !nerd_font(),
        "tests draw without icons, the same everywhere"
    );
}

#[test]
fn names_with_spaces_accents_and_any_case_sort_together() {
    let dir = temp_dir("sort");
    touch(&dir, &["b file.txt", "A.txt", "Ñu.md", "z.txt", "Éclair"]);
    fs::create_dir(dir.join("Zeta dir")).unwrap();
    fs::create_dir(dir.join("alpha")).unwrap();
    let tree = FileTree::new(dir);
    assert_eq!(
        names(&tree),
        [
            "alpha",
            "Zeta dir",
            "A.txt",
            "b file.txt",
            "z.txt",
            "Éclair",
            "Ñu.md"
        ]
    );
}

#[test]
fn dot_hides_and_shows_dotfiles_and_ignored_files_but_never_git() {
    let dir = temp_dir("dot");
    touch(
        &dir,
        &[
            ".env",
            "debug.log",
            "main.rs",
            ".config/app.toml",
            ".git/HEAD",
        ],
    );
    fs::write(dir.join(".gitignore"), "*.log\n").unwrap();
    let mut tree = FileTree::new(dir.clone());
    assert!(tree.show_hidden, "shown at first");
    let all = [".config", ".env", ".gitignore", "debug.log", "main.rs"];
    assert_eq!(names(&tree), all);
    let ignored: Vec<bool> = tree.rows.iter().map(|row| row.ignored).collect();
    assert_eq!(ignored, [false, false, false, true, false]);
    press(&mut tree, KeyCode::Char('.'));
    assert_eq!((names(&tree), tree.show_hidden), (vec!["main.rs"], false));
    press(&mut tree, KeyCode::Char('.'));
    assert_eq!(names(&tree), all);
}

#[test]
fn ignore_rules_from_a_parent_and_a_nested_gitignore_both_apply() {
    let dir = temp_dir("nested-ignore");
    fs::write(dir.join(".gitignore"), "*.tmp\n").unwrap();
    touch(&dir, &["sub/a.tmp", "sub/keep.txt", "sub/local.txt"]);
    fs::write(dir.join("sub/.gitignore"), "local.txt\n").unwrap();
    let mut tree = FileTree::new(dir.clone());
    tree.reveal(&dir.join("sub/keep.txt"));
    let rows: Vec<(&str, bool)> = (tree.rows.iter())
        .map(|row| (row.name.as_str(), row.ignored))
        .collect();
    let expected = [
        ("sub", false),
        (".gitignore", false),
        ("a.tmp", true),
        ("keep.txt", false),
        ("local.txt", true),
        (".gitignore", false),
    ];
    assert_eq!(rows, expected);
    assert_eq!(tree.rows[tree.selected].name, "keep.txt", "revealed");
}

#[test]
fn a_link_to_a_folder_opens_like_a_folder_and_a_broken_link_is_a_file() {
    let dir = temp_dir("links");
    touch(&dir, &["real/inside.txt"]);
    std::os::unix::fs::symlink(dir.join("real"), dir.join("link")).unwrap();
    std::os::unix::fs::symlink(dir.join("missing"), dir.join("broken")).unwrap();
    let mut tree = FileTree::new(dir.clone());
    let kinds: Vec<(&str, bool)> = (tree.rows.iter())
        .map(|row| (row.name.as_str(), row.is_dir))
        .collect();
    assert_eq!(kinds, [("link", true), ("real", true), ("broken", false)]);
    press(&mut tree, KeyCode::Right);
    assert_eq!(names(&tree), ["link", "inside.txt", "real", "broken"]);
    assert_eq!(
        tree.rows[1].path,
        dir.join("link/inside.txt"),
        "by the link's path"
    );
}

#[test]
fn keys_move_by_row_and_page_and_stop_at_the_ends() {
    let dir = temp_dir("keys");
    let files: Vec<String> = (0..10).map(|i| format!("f{i}")).collect();
    touch(&dir, &files.iter().map(String::as_str).collect::<Vec<_>>());
    let mut tree = FileTree::new(dir.clone());
    tree.area = Rect::new(0, 0, 20, 4);
    let mut at = |code| {
        press(&mut tree, code);
        tree.selected
    };
    use KeyCode::{Down, End, Home, PageDown, PageUp, Up};
    let moves = [
        Up, PageDown, PageDown, PageDown, Down, PageUp, Home, End, PageUp, PageUp, PageUp,
    ];
    assert_eq!(moves.map(&mut at), [0, 4, 8, 9, 9, 5, 0, 9, 5, 1, 0]);
    let with = |tree: &mut FileTree, modifiers| {
        let cmd = tree.on_key(KeyEvent::new(KeyCode::Down, modifiers));
        (said(cmd, &dir), tree.selected)
    };
    assert_eq!(
        with(&mut tree, KeyModifiers::ALT),
        ("nothing".to_owned(), 0),
        "Alt is the app's"
    );
    assert_eq!(
        with(&mut tree, KeyModifiers::CONTROL),
        ("nothing".to_owned(), 0)
    );
}

#[test]
fn right_opens_then_enters_a_folder_and_left_closes_it_or_does_nothing_at_the_top() {
    let dir = temp_dir("right-left");
    touch(&dir, &["sub/x", "top"]);
    let mut tree = FileTree::new(dir.clone());
    press(&mut tree, KeyCode::Left);
    assert_eq!(
        (names(&tree), tree.selected),
        (vec!["sub", "top"], 0),
        "a closed top folder"
    );
    press(&mut tree, KeyCode::Right);
    assert_eq!(
        (names(&tree), tree.selected),
        (vec!["sub", "x", "top"], 0),
        "opens"
    );
    press(&mut tree, KeyCode::Right);
    assert_eq!(tree.selected, 1, "an open folder's Right goes into it");
    press(&mut tree, KeyCode::Right);
    assert_eq!(tree.selected, 1, "a file's does nothing");
    press(&mut tree, KeyCode::End);
    press(&mut tree, KeyCode::Left);
    assert_eq!(tree.selected, 2, "nor Left on a top-level file");
    press(&mut tree, KeyCode::Home);
    press(&mut tree, KeyCode::Enter);
    assert_eq!(names(&tree), ["sub", "top"], "Enter folds a folder too");
}

#[test]
fn keys_ask_for_new_files_renames_copies_and_paths_in_the_right_folder() {
    let dir = temp_dir("commands");
    touch(&dir, &["sub/inner.txt", "top.txt"]);
    let mut tree = FileTree::new(dir.clone());
    tree.reveal(&dir.join("sub/inner.txt"));
    let mut key = |code| said(press(&mut tree, code), &dir);
    assert_eq!(key(KeyCode::Char('n')), "new file in sub");
    assert_eq!(key(KeyCode::Char('N')), "new folder in sub");
    assert_eq!(key(KeyCode::Char('O')), "reveal sub");
    assert_eq!(key(KeyCode::Char('t')), "terminal in sub");
    assert_eq!(key(KeyCode::Char('r')), "rename sub/inner.txt");
    assert_eq!(key(KeyCode::F(2)), "rename sub/inner.txt");
    assert_eq!(key(KeyCode::Char('D')), "duplicate sub/inner.txt");
    assert_eq!(
        key(KeyCode::Char('y')),
        "copy the relative path of sub/inner.txt"
    );
    assert_eq!(
        key(KeyCode::Char('Y')),
        "copy the absolute path of sub/inner.txt"
    );
    assert_eq!(key(KeyCode::Char('d')), "trash sub/inner.txt");
    assert_eq!(key(KeyCode::Enter), "open sub/inner.txt");
    key(KeyCode::Home);
    assert_eq!(
        key(KeyCode::Char('n')),
        "new file in sub",
        "a folder takes them itself"
    );
    key(KeyCode::End);
    assert_eq!(
        key(KeyCode::Char('N')),
        "new folder in .",
        "a top-level file's is the root"
    );
    assert_eq!(key(KeyCode::Char('z')), "nothing");
    let shift_delete = tree.on_key(KeyEvent::new(KeyCode::Delete, KeyModifiers::SHIFT));
    assert_eq!(
        said(shift_delete, &dir),
        "delete top.txt",
        "Shift deletes for good"
    );
}

#[test]
fn copy_and_cut_fill_the_clipboard_and_paste_goes_into_the_selected_folder() {
    let dir = temp_dir("clipboard");
    fs::create_dir(dir.join("sub")).unwrap();
    touch(&dir, &["a.txt", "b.txt"]);
    let mut tree = FileTree::new(dir.clone());
    let ctrl = |tree: &mut FileTree, c| {
        let cmd = tree.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL));
        said(cmd, &dir)
    };
    let empty = "Nothing to paste: copy or cut files first.";
    assert_eq!(ctrl(&mut tree, 'v'), empty);
    assert_eq!(said(press(&mut tree, KeyCode::Char('p')), &dir), empty);
    press(&mut tree, KeyCode::Down);
    let copied = "Copied 1 item. Ctrl+V pastes into the selected folder.";
    assert_eq!(ctrl(&mut tree, 'c'), copied);
    assert_eq!(
        (names_of(&tree.clip), tree.cut),
        (vec!["a.txt".to_owned()], false)
    );
    press(&mut tree, KeyCode::Home);
    assert_eq!(ctrl(&mut tree, 'v'), "copy a.txt into sub");
    press(&mut tree, KeyCode::End);
    assert_eq!(
        said(press(&mut tree, KeyCode::Char('p')), &dir),
        "copy a.txt into ."
    );
    press(&mut tree, KeyCode::Esc);
    assert_eq!(tree.clip.len(), 1, "Esc keeps what was copied");

    ctrl(&mut tree, 'a');
    let cut = "Cut 3 items. Ctrl+V pastes into the selected folder.";
    assert_eq!(said(press(&mut tree, KeyCode::Char('x')), &dir), cut);
    assert!(tree.cut);
    assert_eq!(ctrl(&mut tree, 'v'), "move a.txt b.txt sub into .");
    press(&mut tree, KeyCode::Esc);
    assert!(tree.clip.is_empty(), "but drops what was cut");
    assert_eq!(
        said(press(&mut tree, KeyCode::Char('c')), &dir),
        copied,
        "the cursor's row"
    );
    assert_eq!(ctrl(&mut tree, 'z'), "nothing");

    let mut nothing = FileTree::new(temp_dir("clipboard-empty"));
    assert_eq!(
        ctrl(&mut nothing, 'c'),
        "nothing",
        "an empty folder has nothing to copy"
    );
    assert!(nothing.targets().is_empty());
}

#[test]
fn shift_click_picks_a_range_ctrl_click_adds_the_cursor_and_a_right_click_keeps_picks() {
    use MouseButton::{Left, Right};
    use MouseEventKind::{Down, Drag, ScrollUp, Up};
    let dir = temp_dir("mouse-picks");
    touch(&dir, &["a", "b", "c", "d", "e"]);
    let mut tree = FileTree::new(dir.clone());
    tree.area = Rect::new(0, 0, 20, 10);
    let mouse = |tree: &mut FileTree, kind, row, modifiers| {
        said(tree.on_mouse(click(kind, row, modifiers)), &dir)
    };
    let (plain, shift, ctrl) = (
        KeyModifiers::NONE,
        KeyModifiers::SHIFT,
        KeyModifiers::CONTROL,
    );
    mouse(&mut tree, Down(Left), 1, plain);
    assert_eq!(mouse(&mut tree, Up(Left), 1, plain), "open b");
    mouse(&mut tree, Down(Left), 3, shift);
    assert_eq!(
        mouse(&mut tree, Up(Left), 3, shift),
        "nothing",
        "a Shift+click doesn't open"
    );
    assert_eq!(mouse(&mut tree, Down(Right), 2, plain), "menu at 3,2");
    assert_eq!(
        names_of(&tree.targets()),
        ["b", "c", "d"],
        "on a picked row, the picks stay"
    );
    assert_eq!(tree.selected, 2);
    mouse(&mut tree, Down(Right), 4, plain);
    assert_eq!(names_of(&tree.targets()), ["e"], "on another, they go");
    mouse(&mut tree, Down(Left), 0, ctrl);
    assert_eq!(
        names_of(&tree.targets()),
        ["a", "e"],
        "Ctrl+click picks the cursor's row too"
    );
    mouse(&mut tree, Down(Left), 0, ctrl);
    assert_eq!(names_of(&tree.targets()), ["e"], "again, it unpicks");
    assert_eq!(
        mouse(&mut tree, Up(Left), 0, plain),
        "nothing",
        "no press to let go of"
    );
    assert_eq!(mouse(&mut tree, Drag(Left), 2, plain), "nothing");
    mouse(&mut tree, Down(Left), 7, plain);
    assert!(tree.targets().is_empty(), "below the rows, nothing");
    assert_eq!((tree.selected, tree.selected_rect()), (5, None));
    mouse(&mut tree, Down(Left), 2, shift);
    assert_eq!(
        names_of(&tree.targets()),
        ["c"],
        "Shift+click from nothing picks one row"
    );
    mouse(&mut tree, ScrollUp, 0, plain);
    assert_eq!(tree.top, 0, "nothing above the top");
}

#[test]
fn folding_drops_the_picks_inside_and_refresh_keeps_the_cursor_on_its_path() {
    let dir = temp_dir("fold");
    touch(&dir, &["sub/x", "sub/y", "z"]);
    let mut tree = FileTree::new(dir.clone());
    press(&mut tree, KeyCode::Right);
    press(&mut tree, KeyCode::Down);
    press(&mut tree, KeyCode::Char(' '));
    press(&mut tree, KeyCode::Char(' '));
    assert_eq!(names_of(&tree.targets()), ["x", "y"]);
    press(&mut tree, KeyCode::Home);
    press(&mut tree, KeyCode::Left);
    assert_eq!(names(&tree), ["sub", "z"]);
    assert_eq!(
        names_of(&tree.targets()),
        ["sub"],
        "hidden rows aren't picked"
    );

    press(&mut tree, KeyCode::End);
    fs::create_dir(dir.join("a-new")).unwrap();
    press(&mut tree, KeyCode::Char('R'));
    assert_eq!(
        (names(&tree), tree.selected),
        (vec!["a-new", "sub", "z"], 2),
        "still on z"
    );
    fs::remove_file(dir.join("z")).unwrap();
    press(&mut tree, KeyCode::Char('R'));
    assert_eq!(
        (names(&tree), tree.selected),
        (vec!["a-new", "sub"], 1),
        "z is gone: its place"
    );
    tree.area = Rect::new(0, 0, 20, 10);
    tree.on_mouse(click(
        MouseEventKind::Down(MouseButton::Left),
        9,
        KeyModifiers::NONE,
    ));
    press(&mut tree, KeyCode::Char('R'));
    assert_eq!(tree.selected, 2, "nothing selected stays so");
    press(&mut tree, KeyCode::Up);
    assert_eq!(tree.selected, 1, "Up from nothing goes to the last row");
}

#[test]
fn rows_draw_their_depth_chevron_git_marks_and_states() {
    use ratatui::{Terminal, backend::TestBackend};
    let dir = temp_dir("draw");
    touch(
        &dir,
        &[
            "src/lib.rs",
            "src/main.rs",
            "new.txt",
            "README.md",
            "target/out",
        ],
    );
    fs::write(dir.join(".gitignore"), "target\n").unwrap();
    let mut tree = FileTree::new(dir.clone());
    tree.reveal(&dir.join("src/main.rs"));
    let changes = HashMap::from([
        (dir.join("src/main.rs"), Change::Modified),
        (dir.join("new.txt"), Change::Added),
    ]);
    assert!(tree.set_changes(changes.clone()));
    assert!(!tree.set_changes(changes), "the same marks change nothing");
    assert_eq!(
        tree.changed_dirs,
        HashSet::from([dir.join("src")]),
        "not the root"
    );
    let mut terminal = Terminal::new(TestBackend::new(24, 8)).unwrap();
    let mut draw = |tree: &mut FileTree, focused| {
        terminal
            .draw(|frame| tree.draw(frame, frame.area(), focused))
            .unwrap();
        terminal.backend().buffer().clone()
    };
    let buffer = draw(&mut tree, true);
    let rows: Vec<String> = (0..8)
        .map(|y| (0..24).map(|x| buffer[(x, y)].symbol()).collect())
        .collect();
    let expected = [
        format!("▾ src{}•", " ".repeat(18)),
        format!("│   lib.rs{}", " ".repeat(14)),
        format!("│   main.rs{}M", " ".repeat(12)),
        format!("▸ target{}", " ".repeat(16)),
        format!("  .gitignore{}", " ".repeat(12)),
        format!("  new.txt{}A", " ".repeat(14)),
        format!("  README.md{}", " ".repeat(13)),
        " ".repeat(24),
    ];
    assert_eq!(rows, expected);
    assert_eq!(
        buffer[(2, 0)].fg,
        Color::Yellow,
        "a folder with a change inside"
    );
    assert_eq!(buffer[(2, 3)].fg, Color::DarkGray, "ignored, dimmed");
    assert_eq!(buffer[(2, 5)].fg, Color::Green, "added");
    assert_eq!(buffer[(4, 1)].fg, Color::Reset);
    assert_eq!(buffer[(4, 2)].fg, Color::Black, "the cursor's row, focused");
    assert_eq!(tree.selected_rect(), Some(Rect::new(0, 2, 24, 1)));

    tree.set_active(Some(&dir.join("README.md")));
    assert_eq!(
        tree.rows[tree.selected].name, "README.md",
        "the editor's file is revealed"
    );
    press(&mut tree, KeyCode::Up);
    tree.clip = vec![dir.join("new.txt")];
    tree.cut = true;
    tree.picked.insert(dir.join("src/lib.rs"));
    let buffer = draw(&mut tree, false);
    assert_eq!(buffer[(2, 6)].bg, Color::DarkGray, "the editor's file");
    assert!(
        buffer[(2, 5)].modifier.contains(Modifier::REVERSED),
        "the cursor, unfocused"
    );
    assert_eq!(
        (buffer[(4, 1)].fg, buffer[(4, 1)].bg),
        (Color::Black, Color::Gray),
        "picked"
    );
    press(&mut tree, KeyCode::Up);
    let buffer = draw(&mut tree, false);
    assert!(
        buffer[(2, 5)].modifier.contains(Modifier::ITALIC),
        "cut, faded"
    );

    tree.icons = true;
    let buffer = draw(&mut tree, false);
    assert_eq!(buffer[(2, 0)].symbol(), "\u{e5fe}", "an open folder's icon");
    assert_eq!(
        buffer[(2, 3)].fg,
        Color::DarkGray,
        "an ignored row's icon is dimmed too"
    );

    let mut empty = FileTree::new(temp_dir("draw-empty"));
    let buffer = draw(&mut empty, true);
    let row: String = (0..24).map(|x| buffer[(x, 0)].symbol()).collect();
    assert_eq!(row, format!("{:<24}", "Empty folder."));
}

#[test]
fn the_editors_file_is_revealed_once_and_paths_outside_the_project_are_left_alone() {
    let dir = temp_dir("reveal");
    touch(&dir, &["a/b/c.txt", "top.txt"]);
    let mut tree = FileTree::new(dir.clone());
    let deep = dir.join("a/b/c.txt");
    tree.set_active(Some(&deep));
    assert_eq!(
        (names(&tree), tree.selected),
        (vec!["a", "b", "c.txt", "top.txt"], 2)
    );
    press(&mut tree, KeyCode::Home);
    tree.set_active(Some(&deep));
    assert_eq!(
        tree.selected, 0,
        "the same file again doesn't move the cursor"
    );
    tree.set_active(None);
    assert_eq!((tree.active.clone(), tree.selected), (None, 0));
    tree.reveal(Path::new("/etc/passwd"));
    assert_eq!(
        (names(&tree), tree.selected),
        (vec!["a", "b", "c.txt", "top.txt"], 0)
    );
}

#[test]
fn check_disk_watches_open_folders_only_and_notices_removals() {
    let dir = temp_dir("watch-open");
    touch(&dir, &["closed/y", "sub/x", "a.txt"]);
    let mut tree = FileTree::new(dir.clone());
    tree.reveal(&dir.join("sub/x"));
    let watched: BTreeSet<PathBuf> = tree.seen.keys().cloned().collect();
    assert_eq!(
        watched,
        BTreeSet::from([dir.clone(), dir.join("sub")]),
        "not the closed folder"
    );
    tree.seen
        .insert(dir.join("sub"), Some(SystemTime::UNIX_EPOCH));
    fs::remove_file(dir.join("sub/x")).unwrap();
    assert!(tree.check_disk());
    assert_eq!(names(&tree), ["closed", "sub", "a.txt"]);
    assert!(!tree.check_disk(), "nothing changed since");
}

#[test]
fn free_name_counts_up_copies_and_keeps_dots_spaces_and_accents() {
    let dir = temp_dir("free-name");
    touch(
        &dir,
        &[
            "my file.txt",
            "my file copy.txt",
            "archive.tar.gz",
            "café.md",
            "Makefile",
        ],
    );
    std::os::unix::fs::symlink(dir.join("nowhere"), dir.join("ghost")).unwrap();
    let free = |name: &str| free_name(&dir, OsStr::new(name), false);
    assert_eq!(
        free("new.txt"),
        dir.join("new.txt"),
        "a free name is itself"
    );
    assert_eq!(free("my file.txt"), dir.join("my file copy 2.txt"));
    assert_eq!(
        free("archive.tar.gz"),
        dir.join("archive.tar copy.gz"),
        "the last extension"
    );
    assert_eq!(free("café.md"), dir.join("café copy.md"));
    assert_eq!(free("Makefile"), dir.join("Makefile copy"));
    assert_eq!(
        free("ghost"),
        dir.join("ghost copy"),
        "a broken link still takes its name"
    );
}

#[test]
fn copy_all_copies_folders_deeply_and_links_as_links() {
    let dir = temp_dir("copy-all");
    let src = dir.join("src");
    touch(&src, &["a.txt", "deep/b.txt"]);
    fs::create_dir(src.join("empty")).unwrap();
    std::os::unix::fs::symlink("a.txt", src.join("link")).unwrap();
    let dst = dir.join("dst");
    copy_all(&src, &dst).unwrap();
    assert_eq!(fs::read_to_string(dst.join("a.txt")).unwrap(), "a.txt");
    assert_eq!(
        fs::read_to_string(dst.join("deep/b.txt")).unwrap(),
        "deep/b.txt"
    );
    assert!(dst.join("empty").is_dir());
    assert_eq!(
        fs::read_link(dst.join("link")).unwrap(),
        Path::new("a.txt"),
        "still relative"
    );
    let again = copy_all(&src, &dst).unwrap_err();
    assert_eq!(
        again.kind(),
        ErrorKind::AlreadyExists,
        "never merged into a folder there"
    );
    let missing = copy_all(&dir.join("missing"), &dir.join("x")).unwrap_err();
    assert_eq!(missing.kind(), ErrorKind::NotFound);
}

#[test]
fn delete_removes_files_and_folders_and_counts_every_entry_inside() {
    let dir = temp_dir("delete-all");
    touch(
        &dir,
        &["file", "folder/.hidden", "folder/debug.log", "folder/sub/a"],
    );
    fs::write(dir.join("folder/.gitignore"), "*.log\n").unwrap();
    assert_eq!(
        count_inside(&dir.join("folder")),
        5,
        "hidden and ignored ones too"
    );
    fs::create_dir(dir.join("none")).unwrap();
    assert_eq!(count_inside(&dir.join("none")), 0);
    std::os::unix::fs::symlink(dir.join("file"), dir.join("link")).unwrap();
    delete(&dir.join("link")).unwrap();
    assert!(dir.join("file").exists(), "a link's file stays");
    delete(&dir.join("file")).unwrap();
    delete(&dir.join("folder")).unwrap();
    let left: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(left, ["none"]);
    assert_eq!(
        delete(&dir.join("file")).unwrap_err().kind(),
        ErrorKind::NotFound
    );
}

#[test]
fn to_trash_in_tests_deletes_every_path_and_stops_at_a_missing_one() {
    let dir = temp_dir("trash");
    touch(&dir, &["a", "b", "folder/c"]);
    assert_eq!(to_trash(&[dir.join("a"), dir.join("folder")]), Ok(()));
    assert!(!dir.join("a").exists() && !dir.join("folder").exists());
    let err = to_trash(&[dir.join("missing"), dir.join("b")]).unwrap_err();
    assert!(err.contains("No such file or directory"), "{err}");
    assert!(dir.join("b").exists(), "nothing after the failure");
}

#[test]
fn paste_stops_at_the_first_failure_and_moves_nothing_onto_where_it_is() {
    let dir = temp_dir("paste-edges");
    touch(&dir, &["a.txt", "b.txt", "sub/inside.txt"]);
    fs::create_dir(dir.join("dest")).unwrap();
    let mut done = Vec::new();
    let sources = [
        dir.join("a.txt"),
        dir.join("missing.txt"),
        dir.join("b.txt"),
    ];
    let err = paste(&sources, &dir.join("dest"), false, &mut done).unwrap_err();
    assert_eq!(err, "missing.txt: No such file or directory (os error 2)");
    assert_eq!(
        done,
        [(dir.join("a.txt"), dir.join("dest/a.txt"))],
        "what came before stays"
    );
    assert!(!dir.join("dest/b.txt").exists(), "and nothing after");

    done.clear();
    paste(&[dir.join("b.txt")], &dir, true, &mut done).unwrap();
    paste(&[dir.join("sub")], &dir.join("sub"), true, &mut done).unwrap();
    assert!(done.is_empty(), "moved where they already are, they stay");
    assert!(dir.join("b.txt").exists() && dir.join("sub/inside.txt").exists());
    paste(&[dir.join("sub")], &dir.join("dest"), true, &mut done).unwrap();
    assert_eq!(done, [(dir.join("sub"), dir.join("dest/sub"))]);
    let moved = fs::read_to_string(dir.join("dest/sub/inside.txt")).unwrap();
    assert_eq!(
        (moved.as_str(), dir.join("sub").exists()),
        ("sub/inside.txt", false)
    );
    let root = paste(&[PathBuf::from("/")], &dir, false, &mut done);
    assert_eq!(root, Err("Can't paste the project root".to_owned()));
}

fn list_rows(keys: &[&str]) -> Vec<(Line<'static>, String)> {
    let line = |key: &str| {
        Line::raw(if key.is_empty() {
            "title".to_owned()
        } else {
            key.to_owned()
        })
    };
    keys.iter()
        .map(|key| (line(key), (*key).to_owned()))
        .collect()
}

#[test]
fn a_list_skips_rows_that_cannot_open_and_keeps_its_key_across_updates() {
    let mut list = List::default();
    assert_eq!(list.selected_key(), None);
    list.set_rows(list_rows(&["", "a", "b", "", "c"]));
    assert_eq!(
        (list.selected, list.selected_key()),
        (1, Some("a")),
        "off the title"
    );
    let mut at = |code| {
        assert!(list.on_key(KeyEvent::new(code, KeyModifiers::NONE)));
        list.selected
    };
    use KeyCode::{Down, End, Home, Up};
    assert_eq!(
        [Down, Down, Down, Up, Up, Up, End, Home].map(&mut at),
        [2, 4, 4, 2, 1, 1, 4, 1]
    );
    assert!(
        !list.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
        "not a move"
    );
    list.area = Rect::new(0, 0, 10, 3);
    assert!(list.on_key(KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE)));
    assert_eq!(list.selected, 4, "a page is as tall as the list");
    list.set_rows(list_rows(&["", "c", "", "a"]));
    assert_eq!(list.selected_key(), Some("c"), "the same key where it went");
    list.set_rows(list_rows(&["x", "y"]));
    assert_eq!(
        list.selected_key(),
        Some("y"),
        "its place when the key is gone"
    );
    list.set_rows(list_rows(&["", ""]));
    assert_eq!(
        (list.selected, list.selected_key()),
        (1, None),
        "nothing to open"
    );
    list.set_rows(Vec::new());
    assert_eq!((list.selected, list.selected_key()), (0, None));
}

#[test]
fn a_list_click_selects_a_row_that_opens_and_the_wheel_moves_three() {
    use ratatui::{Terminal, backend::TestBackend};
    let mut list = List::default();
    let keys = ["", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "r8", "r9"];
    list.set_rows(list_rows(&keys));
    let mut terminal = Terminal::new(TestBackend::new(11, 8)).unwrap();
    let area = Rect::new(0, 2, 10, 4);
    terminal
        .draw(|frame| list.draw(frame, area, true, ""))
        .unwrap();
    let mut at = |kind, row| {
        (
            list.on_mouse(click(kind, row, KeyModifiers::NONE)),
            list.selected,
        )
    };
    use MouseEventKind::{Down, ScrollDown, ScrollUp};
    let left = Down(MouseButton::Left);
    assert_eq!(at(left, 2), (false, 1), "a title can't be clicked");
    assert_eq!(at(left, 5), (true, 3));
    assert_eq!(at(left, 1), (false, 3), "above the list");
    let wheel = [
        ScrollDown, ScrollDown, ScrollDown, ScrollUp, ScrollUp, ScrollUp, ScrollUp,
    ];
    let moved = wheel.map(|kind| at(kind, 0).1);
    assert_eq!(moved, [6, 9, 9, 6, 3, 1, 1], "off the title at the top");
}

#[test]
fn a_list_draws_its_selection_plain_and_highlighted_with_a_scrollbar_when_long() {
    use ratatui::{Terminal, backend::TestBackend};
    let mut terminal = Terminal::new(TestBackend::new(11, 3)).unwrap();
    let area = Rect::new(0, 0, 10, 3);
    let mut draw = |list: &mut List, focused| {
        terminal
            .draw(|frame| list.draw(frame, area, focused, "No changes"))
            .unwrap();
        terminal.backend().buffer().clone()
    };
    let mut list = List::default();
    let buffer = draw(&mut list, true);
    let row: String = (0..11).map(|x| buffer[(x, 0)].symbol()).collect();
    assert_eq!(row, "No changes ");
    assert_eq!(buffer[(0, 0)].fg, crate::ui::theme::MUTED);

    let red = Style::new().fg(Color::Red);
    let rows = (0..10)
        .map(|i| (Line::styled(format!("row {i}"), red), format!("k{i}")))
        .collect();
    list.set_rows(rows);
    let buffer = draw(&mut list, false);
    assert!(
        buffer[(0, 0)].modifier.contains(Modifier::REVERSED),
        "the selection"
    );
    assert_eq!(
        buffer[(0, 0)].fg,
        Color::Reset,
        "plain, not in its own colors"
    );
    assert_eq!(buffer[(0, 1)].fg, Color::Red, "the others keep theirs");
    let thumb: Vec<&str> = (0..3).map(|y| buffer[(10, y)].symbol()).collect();
    assert_eq!(thumb, ["┃", " ", " "], "at the top");
    list.on_key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE));
    let buffer = draw(&mut list, false);
    let shown: Vec<String> = (0..3)
        .map(|y| (0..5).map(|x| buffer[(x, y)].symbol()).collect())
        .collect();
    assert_eq!(shown, ["row 7", "row 8", "row 9"]);
    let thumb: Vec<&str> = (0..3).map(|y| buffer[(10, y)].symbol()).collect();
    assert_eq!(thumb, [" ", " ", "┃"], "at the bottom");
}
