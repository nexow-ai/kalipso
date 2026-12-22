//! Unit tests for `src/panes/editor.rs`. Compiled as its `tests` module through the `#[path]` there, so
//! they reach private items.

use super::*;

fn plain(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn with(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
    KeyEvent::new(code, modifiers)
}

fn typed(buf: &mut Buffer, text: &str) {
    for c in text.chars() {
        buf.edit_key(plain(KeyCode::Char(c)), 10, "");
    }
}

#[test]
fn typing_undoes_by_word_and_redo_restores_it() {
    let mut buf = Buffer::from_text("");
    typed(&mut buf, "hello world");
    assert_eq!(buf.text(), "hello world");
    buf.undo();
    assert_eq!(buf.text(), "hello");
    buf.undo();
    assert_eq!(buf.text(), "");
    assert!(!buf.undo());
    assert!(buf.redo());
    assert!(buf.redo());
    assert!(!buf.redo(), "nothing left to redo");
    assert_eq!(buf.text(), "hello world");
    assert_eq!(buf.cursor, Pos { line: 0, col: 11 });
}

#[test]
fn multiline_edits_round_trip_through_undo() {
    let mut buf = Buffer::from_text("one\ntwo\nthree");
    buf.set_cursor(Pos { line: 0, col: 1 }, false);
    buf.set_cursor(Pos { line: 2, col: 2 }, true);
    assert_eq!(buf.selected_text().unwrap(), "ne\ntwo\nth");
    buf.insert("X\nY");
    assert_eq!(buf.text(), "oX\nYree");
    assert_eq!(buf.cursor, Pos { line: 1, col: 1 });
    buf.undo();
    assert_eq!(buf.text(), "one\ntwo\nthree");
    buf.redo();
    assert_eq!(buf.text(), "oX\nYree");
}

#[test]
fn backspace_joins_lines_and_handles_graphemes() {
    let mut buf = Buffer::from_text("a\ne\u{301}");
    buf.set_cursor(
        Pos {
            line: 1,
            col: "e\u{301}".len(),
        },
        false,
    );
    buf.edit_key(plain(KeyCode::Backspace), 10, "");
    assert_eq!(buf.text(), "a\n");
    buf.edit_key(plain(KeyCode::Backspace), 10, "");
    assert_eq!(buf.text(), "a");
    buf.undo();
    assert_eq!(buf.text(), "a\ne\u{301}");
}

#[test]
fn dirty_tracks_the_save_point_through_undo() {
    let mut buf = Buffer::from_text("x");
    assert!(!buf.is_dirty());
    buf.insert("a");
    assert!(buf.is_dirty());
    buf.mark_saved();
    assert!(!buf.is_dirty());
    buf.insert("b");
    assert!(buf.is_dirty());
    buf.undo();
    assert!(!buf.is_dirty(), "back at the save point");
    buf.undo();
    assert!(buf.is_dirty(), "before the save point");
    buf.insert("c");
    buf.undo();
    assert!(buf.is_dirty(), "the old save point is unreachable now");
}

#[test]
fn typing_after_save_does_not_merge_into_saved_state() {
    let mut buf = Buffer::from_text("");
    typed(&mut buf, "ab");
    buf.mark_saved();
    typed(&mut buf, "cd");
    buf.undo();
    assert_eq!(buf.text(), "ab");
    assert!(!buf.is_dirty());
}

#[test]
fn word_motion_stops_at_class_changes() {
    let mut buf = Buffer::from_text("foo.bar  baz");
    let ctrl = KeyModifiers::CONTROL;
    buf.edit_key(with(KeyCode::Right, ctrl), 10, "");
    assert_eq!(buf.cursor.col, 3);
    buf.edit_key(with(KeyCode::Right, ctrl), 10, "");
    assert_eq!(buf.cursor.col, 4);
    buf.edit_key(with(KeyCode::Right, ctrl), 10, "");
    assert_eq!(buf.cursor.col, 9);
    buf.edit_key(with(KeyCode::Right, ctrl), 10, "");
    assert_eq!(buf.cursor.col, 12);
    buf.edit_key(with(KeyCode::Left, ctrl), 10, "");
    assert_eq!(buf.cursor.col, 9);
    buf.edit_key(with(KeyCode::Left, ctrl), 10, "");
    assert_eq!(buf.cursor.col, 4);
}

#[test]
fn vertical_moves_keep_the_display_column_across_tabs_and_wide_chars() {
    let mut buf = Buffer::from_text("\tabc\n日本語x\nabcdefgh");
    buf.set_cursor(Pos { line: 0, col: 3 }, false); // display col 6
    buf.edit_key(plain(KeyCode::Down), 10, "");
    assert_eq!(
        buf.cursor,
        Pos {
            line: 1,
            col: "日本語".len()
        }
    );
    buf.edit_key(plain(KeyCode::Down), 10, "");
    assert_eq!(buf.cursor, Pos { line: 2, col: 6 });
}

#[test]
fn enter_keeps_indent_and_tab_indents_selection() {
    let mut buf = Buffer::from_text("    code");
    buf.set_cursor(Pos { line: 0, col: 8 }, false);
    buf.edit_key(plain(KeyCode::Enter), 10, "");
    assert_eq!(buf.text(), "    code\n    ");

    let mut buf = Buffer::from_text("a\nb");
    buf.edit_key(with(KeyCode::Char('a'), KeyModifiers::CONTROL), 10, "");
    buf.edit_key(plain(KeyCode::Tab), 10, "");
    assert_eq!(buf.text(), "    a\n    b");
    buf.edit_key(plain(KeyCode::BackTab), 10, "");
    assert_eq!(buf.text(), "a\nb");
}

#[test]
fn cut_without_selection_takes_the_line() {
    let mut buf = Buffer::from_text("one\ntwo\nthree");
    buf.set_cursor(Pos { line: 1, col: 1 }, false);
    let out = buf.edit_key(with(KeyCode::Char('x'), KeyModifiers::CONTROL), 10, "");
    assert_eq!(out, Outcome::Copied("two\n".to_owned()));
    assert_eq!(buf.text(), "one\nthree");
    buf.edit_key(
        with(KeyCode::Char('v'), KeyModifiers::CONTROL),
        10,
        "pasted",
    );
    assert_eq!(buf.text(), "one\npastedthree");
}

#[test]
fn find_wraps_and_uses_smart_case() {
    let mut buf = Buffer::from_text("Alpha beta\ngamma alpha");
    assert!(buf.find("alpha", true));
    assert_eq!(buf.selection().unwrap().0, Pos { line: 0, col: 0 });
    assert!(buf.find("alpha", true));
    assert_eq!(buf.selection().unwrap().0, Pos { line: 1, col: 6 });
    assert!(buf.find("alpha", true), "wraps to the top");
    assert_eq!(buf.selection().unwrap().0, Pos { line: 0, col: 0 });
    assert!(buf.find("alpha", false), "backwards wraps to the bottom");
    assert_eq!(buf.selection().unwrap().0, Pos { line: 1, col: 6 });
    buf.set_cursor(Pos { line: 1, col: 0 }, false);
    assert!(buf.find("Alpha", true), "uppercase query is case-sensitive");
    assert_eq!(buf.selection().unwrap().0, Pos { line: 0, col: 0 });
    assert!(!buf.find("zzz", true));
}

fn temp_dir(name: &str) -> PathBuf {
    crate::test_support::dir(&format!("editor-{name}"))
}

fn save_round_trip(dir: &Path, original: &[u8]) -> Vec<u8> {
    let path = dir.join("file.txt");
    fs::write(&path, original).unwrap();
    let (text, crlf) = load_text(&path).unwrap();
    let mut doc = Doc::new(Some(path.clone()), &text, crlf);
    doc.save_to(&path).unwrap();
    fs::read(&path).unwrap()
}

#[test]
fn saving_reproduces_line_endings_exactly() {
    let dir = temp_dir("endings");
    for original in [
        &b"a\nb\n"[..],
        b"a\nb",
        b"a\r\nb\r\n",
        b"a\r\nb",
        b"mixed\r\nendings\nhere\r\n",
        b"",
        b"\n\n",
    ] {
        assert_eq!(
            save_round_trip(&dir, original),
            original,
            "{:?}",
            String::from_utf8_lossy(original)
        );
    }
}

#[test]
fn save_keeps_permissions_and_follows_symlinks_and_leaves_no_temp_file() {
    use std::os::unix::fs::symlink;
    let dir = temp_dir("save");
    let real = dir.join("real.sh");
    fs::write(&real, "old").unwrap();
    fs::set_permissions(&real, fs::Permissions::from_mode(0o750)).unwrap();
    let link = dir.join("link.sh");
    symlink(&real, &link).unwrap();
    write_atomic(&link, b"new").unwrap();
    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(fs::read_to_string(&real).unwrap(), "new");
    assert_eq!(
        fs::metadata(&real).unwrap().permissions().mode() & 0o777,
        0o750
    );
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
}

#[test]
fn binary_and_invalid_utf8_files_are_refused() {
    let dir = temp_dir("binary");
    let binary = dir.join("a.bin");
    fs::write(&binary, b"abc\0def").unwrap();
    assert!(load_text(&binary).unwrap_err().contains("binary"));
    let latin = dir.join("b.txt");
    fs::write(&latin, b"caf\xe9").unwrap();
    assert!(load_text(&latin).unwrap_err().contains("UTF-8"));
}

#[test]
fn disk_changes_reload_clean_buffers_and_never_touch_dirty_ones() {
    let dir = temp_dir("conflict");
    let path = dir.join("f.txt");
    fs::write(&path, "one").unwrap();
    let mut editor = Editor::default();
    editor.open(&path).unwrap();

    fs::write(&path, "two!").unwrap();
    assert!(editor.check_disk());
    assert_eq!(editor.docs[0].buf.text(), "two!");
    assert!(!editor.docs[0].buf.is_dirty());
    assert_eq!(editor.docs[0].conflict, None);
    editor.docs[0].buf.undo();
    assert_eq!(editor.docs[0].buf.text(), "one", "a reload can be undone");
    editor.docs[0].buf.redo();

    editor.docs[0].buf.insert("mine ");
    fs::write(&path, "three!!").unwrap();
    assert!(editor.check_disk());
    assert_eq!(editor.docs[0].conflict, Some(Conflict::Changed));
    assert!(
        editor.docs[0].buf.text().contains("mine"),
        "dirty buffer kept"
    );
    assert!(matches!(editor.save(), EditorCmd::ConfirmOverwrite));
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "three!!",
        "not overwritten silently"
    );

    fs::remove_file(&path).unwrap();
    assert!(editor.check_disk());
    assert_eq!(editor.docs[0].conflict, Some(Conflict::Deleted));
    assert!(matches!(editor.save(), EditorCmd::None));
    assert!(path.exists(), "saving a deleted file recreates it");
}

#[test]
fn pipes_and_devices_are_refused_instead_of_hanging() {
    let dir = temp_dir("special");
    let pipe = dir.join("pipe");
    let made = std::process::Command::new("mkfifo")
        .arg(&pipe)
        .status()
        .unwrap();
    assert!(made.success());
    let zero = dir.join("zero");
    std::os::unix::fs::symlink("/dev/zero", &zero).unwrap();
    for path in [pipe, zero, dir.clone()] {
        // On a thread, so getting this wrong fails the test instead of hanging the suite.
        let (done, result) = std::sync::mpsc::channel();
        let opened = path.clone();
        std::thread::spawn(move || done.send(load_text(&opened)));
        let answer = result.recv_timeout(std::time::Duration::from_secs(5));
        let error = answer
            .unwrap_or_else(|_| panic!("{path:?} hung"))
            .unwrap_err();
        assert_eq!(error, "not a regular file", "{path:?}");
    }
}

#[test]
fn the_temp_file_for_a_private_file_is_private_from_the_start() {
    let dir = temp_dir("tempmode");
    let secret = dir.join(".env");
    fs::write(&secret, "KEY=1").unwrap();
    fs::set_permissions(&secret, fs::Permissions::from_mode(0o600)).unwrap();
    let meta = fs::metadata(&secret).unwrap();
    let file = open_temp(&dir.join("tmp"), Some(&meta)).unwrap();
    assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    write_atomic(&secret, b"KEY=2").unwrap();
    assert_eq!(
        fs::metadata(&secret).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

#[test]
fn a_jump_to_a_file_that_cannot_open_moves_nothing() {
    let dir = temp_dir("jump");
    let good = dir.join("good.txt");
    fs::write(&good, "one\ntwo\n").unwrap();
    fs::write(dir.join("binary.bin"), b"a\0b").unwrap();
    let mut editor = Editor::default();
    editor.open(&good).unwrap();
    editor.go_to(1, |_| 0);

    assert!(editor.jump_to(&dir.join("binary.bin"), 0, |_| 0).is_err());
    assert_eq!(editor.docs.len(), 1);
    assert_eq!(editor.docs[0].buf.cursor.line, 1, "the cursor stays put");
    assert!(
        matches!(editor.jump_back(), EditorCmd::Message(_)),
        "and it isn't a place to go back to"
    );

    // Past the end of the file stops at the last line rather than panicking.
    editor.jump_to(&good, 99, |_| 0).unwrap();
    assert_eq!(editor.docs[0].buf.cursor.line, 2);
    assert!(matches!(editor.jump_back(), EditorCmd::None));
    assert_eq!(editor.docs[0].buf.cursor.line, 1);
}

#[test]
fn highlighting_recovers_after_edits_past_a_checkpoint() {
    let mut lines: Vec<String> = (0..600).map(|i| format!("let x{i} = {i};")).collect();
    let syntax = syntax_for_token("rs");
    let mut hl = Highlight::new(syntax);
    for top in [0, 400, 550] {
        hl.prepare(&lines, top, top + 10);
    }
    assert!(hl.cache.contains_key(&555));
    assert!(hl.checkpoints.len() >= 3, "states saved on the way down");
    // Open a block comment above the viewport: everything below must be recoloured.
    let before = hl.cache[&555].clone();
    lines[300] = "/*".to_owned();
    hl.invalidate(300);
    assert!(!hl.cache.contains_key(&555));
    hl.prepare(&lines, 550, 560);
    assert_ne!(hl.cache[&555], before);

    // A long jump starts over a little above the screen, rather than parsing from the top.
    let lines: Vec<String> = (0..5000).map(|i| format!("let x{i} = {i};")).collect();
    let mut hl = Highlight::new(syntax);
    hl.prepare(&lines, 4900, 4910);
    assert!(hl.cache.contains_key(&4905));
    assert_eq!(
        hl.cache.len(),
        SYNC_LINES + 10,
        "only from {SYNC_LINES} lines above"
    );
}

#[test]
fn render_line_expands_tabs_and_hides_control_characters() {
    let line = render_line("a\tb\u{1b}[31m", &[], None, 0, 40);
    let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
    assert_eq!(text, "a   b·[31m");
    assert!(!text.contains('\u{1b}'));
    // Clipped on both sides without splitting a wide character.
    let line = render_line("日本語", &[], None, 1, 3);
    let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
    assert_eq!(text, " 本");
}

#[test]
fn replace_range_selects_the_new_text_and_undoes_in_one_step() {
    let mut buf = Buffer::from_text("let x = 1;\nlet y = 2;");
    let (start, end) = (Pos { line: 0, col: 4 }, Pos { line: 0, col: 5 });
    buf.replace_range(start, end, "width");
    assert_eq!(buf.text(), "let width = 1;\nlet y = 2;");
    assert_eq!(buf.selected_text().as_deref(), Some("width"));
    buf.undo();
    assert_eq!(buf.text(), "let x = 1;\nlet y = 2;");
}

#[test]
fn a_suggestion_is_taken_with_tab_and_goes_away_with_any_other_key() {
    let mut editor = Editor::default();
    editor.new_untitled();
    editor.paste("fn ma");
    let suggest = |editor: &mut Editor| {
        let doc = &editor.docs[0];
        editor.ghost = Some(Ghost {
            doc: 0,
            revision: doc.buf.revision(),
            at: doc.buf.cursor,
            text: "in() {}".into(),
        });
    };
    suggest(&mut editor);
    assert_eq!(editor.hints(), Some(GHOST_HINTS));
    editor.on_key(plain(KeyCode::Tab), "");
    assert_eq!(editor.docs[0].buf.text(), "fn main() {}");
    assert!(editor.ghost.is_none());

    // Another key types as usual, and the suggestion is gone.
    suggest(&mut editor);
    editor.on_key(plain(KeyCode::Char(';')), "");
    assert_eq!(editor.docs[0].buf.text(), "fn main() {};");
    assert!(editor.ghost.is_none());
    editor.on_key(plain(KeyCode::Tab), "");
    assert_eq!(editor.docs[0].buf.text(), "fn main() {};   ");

    // Esc only puts it away, and a stale one never shows.
    suggest(&mut editor);
    editor.on_key(plain(KeyCode::Esc), "");
    assert_eq!(editor.docs[0].buf.text(), "fn main() {};   ");
    suggest(&mut editor);
    editor.docs[0].buf.insert("x");
    assert_eq!(editor.ghost_here(), None);
}

#[test]
fn bats_grammars_find_files_by_name_and_by_extension() {
    let name = |path: &str| syntax_for(Some(Path::new(path)), "").name.as_str();
    assert_eq!(name("src/app.ts"), "TypeScript");
    assert_eq!(name("Cargo.toml"), "TOML");
    assert_eq!(name("Dockerfile"), "Dockerfile");
    assert_eq!(name("build.gradle.kts"), "Kotlin");
    assert_eq!(name("App.svelte"), "Svelte");
    assert_eq!(name("main.zig"), "Zig");
    assert_eq!(name(".gitignore"), "Git Ignore");
    assert_eq!(name("main.rs"), "Rust");
    assert_eq!(syntax_for_token("jsonc").name, "JSON");
    // kalipso.sh says 180+: grammars that open files, Plain Text aside.
    let languages = (syntax().set.syntaxes().iter())
        .filter(|s| !s.file_extensions.is_empty() && s.name != "Plain Text")
        .count();
    assert!(languages >= 180, "{languages} languages");
}

/// The editor drawn on a screen of `width` × `height` cells.
fn drawn(editor: &mut Editor, width: u16, height: u16) -> ratatui::buffer::Buffer {
    use ratatui::{Terminal, backend::TestBackend};
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|frame| editor.draw(frame, frame.area(), true))
        .unwrap();
    terminal.backend().buffer().clone()
}

fn screen(editor: &mut Editor, width: u16, height: u16) -> Vec<String> {
    let buffer = drawn(editor, width, height);
    (0..height)
        .map(|y| (0..width).map(|x| buffer[(x, y)].symbol()).collect())
        .collect()
}

#[test]
fn markdown_opens_as_a_preview_that_alt_v_and_the_switcher_flip() {
    let dir = temp_dir("preview");
    let path = dir.join("README.md");
    fs::write(&path, "# Title\n\nSome *text*.\n").unwrap();
    let mut editor = Editor::default();
    editor.open(&path).unwrap();
    assert!(editor.docs[0].previewing());
    assert_eq!(editor.hints(), Some(PREVIEW_HINTS));
    let rows = screen(&mut editor, 60, 8);
    assert!(rows[0].ends_with(" Preview  Code "), "{:?}", rows[0]);
    assert!(
        rows[1].starts_with(" Title "),
        "no # in a preview: {:?}",
        rows[1]
    );
    // Typing changes nothing in a preview.
    editor.on_key(plain(KeyCode::Char('x')), "");
    assert!(!editor.docs[0].buf.is_dirty());

    editor.on_key(with(KeyCode::Char('v'), KeyModifiers::ALT), "");
    assert_eq!(editor.docs[0].look, Look::Code);
    assert!(screen(&mut editor, 60, 8)[1].contains("# Title"));
    editor.on_key(plain(KeyCode::Char('x')), "");
    assert!(editor.docs[0].buf.is_dirty());

    let click = |column| MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column,
        row: 0,
        modifiers: KeyModifiers::NONE,
    };
    editor.on_mouse(click(48)); // " Preview "
    assert_eq!(editor.docs[0].look, Look::Preview);
    editor.on_mouse(click(57)); // " Code "
    assert_eq!(editor.docs[0].look, Look::Code);
}

#[test]
fn a_markdown_preview_draws_its_pictures_in_place_of_their_alt_text() {
    let dir = temp_dir("figures");
    let path = dir.join("README.md");
    // Stripes, so each half-block cell has two colors and draws a block rather than a space.
    let stripes = |_, y| image::Rgba([255 * (y / 10 % 2) as u8, 0, 255, 255]);
    (image::RgbaImage::from_fn(40, 40, stripes))
        .save(dir.join("dot.png"))
        .unwrap();
    fs::write(
        &path,
        "Top\n\n![Dot](dot.png)\n\n![Gone](gone.png)\n\nEnd\n",
    )
    .unwrap();
    let mut editor = Editor::default();
    editor.open(&path).unwrap();
    let rows = screen(&mut editor, 40, 12);
    let text = rows.join("\n");
    assert!(
        !text.contains("Dot") && text.contains("▣ Gone"),
        "{rows:#?}"
    );
    // 40 pixels in cells of 10 × 20: two rows, between "Top" and the missing picture's alt.
    let at = |needle: &str| rows.iter().position(|row| row.contains(needle)).unwrap();
    assert_eq!(at("▣ Gone") - at("Top"), 5, "{rows:#?}");
    assert!(rows[at("Top") + 2].contains(['▀', '▄']), "{rows:#?}");
}

#[test]
fn a_pdf_opens_a_page_at_a_time() {
    if std::process::Command::new("pdftoppm")
        .arg("-v")
        .output()
        .is_err()
    {
        return eprintln!("skipped: no pdftoppm");
    }
    let path = temp_dir("pdf").join("two.pdf");
    crate::test_support::two_page_pdf(&path);
    let mut editor = Editor::default();
    editor.open(&path).unwrap();
    assert!(editor.docs[0].textless() && editor.read_only() && editor.shows_picture());
    assert_eq!(editor.hints(), Some(PDF_HINTS));
    let caption = |editor: &mut Editor| screen(editor, 30, 8)[7].clone();
    assert!(caption(&mut editor).contains("Page 1 / 2"));
    editor.on_key(with(KeyCode::PageDown, KeyModifiers::NONE), "");
    assert!(caption(&mut editor).contains("Page 2 / 2"));
    editor.on_key(with(KeyCode::Char('s'), KeyModifiers::CONTROL), "");
    assert!(editor.docs[0].save_to(&path).is_err());
}

#[test]
fn an_image_opens_as_a_picture_that_is_never_saved() {
    let dir = temp_dir("image");
    let path = dir.join("dot.png");
    image::RgbaImage::new(4, 2).save(&path).unwrap();
    let before = fs::read(&path).unwrap();
    let mut editor = Editor::default();
    editor.open(&path).unwrap();
    assert!(editor.docs[0].textless() && editor.read_only() && editor.shows_picture());
    let caption = match editor.docs[0].preview.as_ref().map(|p| &p.drawn) {
        Some(Drawn::Picture(shown)) => shown.caption.clone(),
        _ => panic!("no picture"),
    };
    assert_eq!(caption, format!("4 × 2 · PNG · {} B", before.len()));
    assert!(screen(&mut editor, 30, 8)[7].contains("4 × 2 · PNG"));
    editor.on_key(with(KeyCode::Char('s'), KeyModifiers::CONTROL), "");
    assert!(editor.docs[0].save_to(&path).is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn a_double_click_selects_the_word_under_it() {
    let dir = temp_dir("double-click");
    let path = dir.join("main.rs");
    fs::write(&path, "let foo_bar = a.b;\n\n").unwrap();
    let mut editor = Editor::default();
    editor.open(&path).unwrap();
    screen(&mut editor, 60, 8);
    let gutter = editor.gutter;
    let click = |col: u16| MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: gutter + col,
        row: 1, // under the tab row
        modifiers: KeyModifiers::NONE,
    };
    let selected = |editor: &Editor| editor.docs[0].buf.selected_text();

    editor.on_mouse(click(6));
    assert_eq!(selected(&editor), None, "one click only moves the cursor");
    editor.on_mouse(click(6));
    assert_eq!(selected(&editor).as_deref(), Some("foo_bar"));
    editor.on_mouse(click(6));
    assert_eq!(selected(&editor), None, "a third click starts over");

    // Symbols select as runs of their own; past the end of a line, its last word.
    editor.on_mouse(click(12));
    editor.on_mouse(click(12));
    assert_eq!(selected(&editor).as_deref(), Some("="));
    editor.on_mouse(click(30));
    editor.on_mouse(click(30));
    assert_eq!(selected(&editor).as_deref(), Some(";"));

    // An empty line has nothing to select.
    let mut buf = Buffer::from_text("a\n\nb");
    buf.select_word(Pos { line: 1, col: 0 });
    assert_eq!(
        (buf.selection(), buf.cursor),
        (None, Pos { line: 1, col: 0 })
    );
}

fn ctrl(c: char) -> KeyEvent {
    with(KeyCode::Char(c), KeyModifiers::CONTROL)
}

fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
    MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

fn left_click(column: u16, row: u16) -> MouseEvent {
    mouse(MouseEventKind::Down(MouseButton::Left), column, row)
}

/// Writes `text` to `name` in `dir`, and returns its path.
fn file(dir: &Path, name: &str, text: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, text).unwrap();
    path
}

fn text_of(line: &Line) -> String {
    line.spans.iter().map(|s| s.content.as_ref()).collect()
}

fn spans_of(line: &Line) -> Vec<(String, Style)> {
    (line.spans.iter())
        .map(|s| (s.content.to_string(), s.style))
        .collect()
}

fn span(text: &str, style: Style) -> (String, Style) {
    (text.to_owned(), style)
}

/// The caption under the picture an image tab shows.
fn picture_caption(doc: &Doc) -> String {
    match doc.preview.as_ref().map(|p| &p.drawn) {
        Some(Drawn::Picture(shown)) => shown.caption.clone(),
        _ => panic!("no picture"),
    }
}

#[test]
fn end_of_finds_where_inserted_text_stops() {
    let start = Pos { line: 1, col: 3 };
    assert_eq!(
        end_of(start, ""),
        start,
        "nothing inserted ends where it starts"
    );
    assert_eq!(end_of(start, "ab"), Pos { line: 1, col: 5 });
    assert_eq!(end_of(start, "a\nbc"), Pos { line: 2, col: 2 });
    assert_eq!(end_of(start, "x\n"), Pos { line: 2, col: 0 });
    assert_eq!(
        end_of(start, "\n\n日"),
        Pos { line: 3, col: 3 },
        "columns count bytes"
    );
}

#[test]
fn display_columns_count_tabs_wide_characters_and_combining_marks() {
    assert_eq!(col_to_display("", 0), 0);
    assert_eq!(col_to_display("a\tb", 1), 1);
    assert_eq!(
        col_to_display("a\tb", 2),
        4,
        "a tab reaches the next stop of four"
    );
    assert_eq!(
        col_to_display("abcd\tx", 5),
        8,
        "a tab on a stop is a whole stop wide"
    );
    assert_eq!(col_to_display("日本", 3), 2);
    assert_eq!(col_to_display("日本", 6), 4);
    assert_eq!(
        col_to_display("e\u{301}x", 3),
        1,
        "a combining mark takes no column"
    );
    assert_eq!(
        col_to_display("\u{1b}a", 1),
        1,
        "a control character is drawn as one dot"
    );
}

#[test]
fn a_display_column_maps_back_to_the_character_that_covers_it() {
    assert_eq!(display_to_col("日本", 0), 0);
    assert_eq!(
        display_to_col("日本", 1),
        0,
        "the right half of a wide character is that character"
    );
    assert_eq!(display_to_col("日本", 2), 3);
    assert_eq!(display_to_col("\tx", 3), 0, "inside a tab is the tab");
    assert_eq!(display_to_col("\tx", 4), 1);
    assert_eq!(
        display_to_col("e\u{301}x", 1),
        3,
        "a combining mark stays with its letter"
    );
    assert_eq!(display_to_col("abc", 99), 3, "past the end is the end");
    assert_eq!(display_to_col("", 5), 0);
}

#[test]
fn word_characters_are_letters_digits_and_underscores_in_any_script() {
    for c in ['a', 'Z', '7', '_', 'é', '日', 'Ж'] {
        assert!(class_of(c) == CharClass::Word, "{c:?} is part of a word");
    }
    for c in [' ', '\t', '\u{a0}'] {
        assert!(class_of(c) == CharClass::Space, "{c:?} is a space");
    }
    for c in ['.', '-', '(', '"', '→'] {
        assert!(class_of(c) == CharClass::Other, "{c:?} is a symbol");
    }
}

#[test]
fn text_splits_into_lines_and_joins_back_unchanged() {
    for text in ["", "one", "a\nb", "a\nb\n", "\n\n", "tab\there\r\nstray"] {
        assert_eq!(Buffer::from_text(text).text(), text);
    }
    assert_eq!(
        Buffer::from_text("").lines(),
        [""],
        "an empty file has one empty line"
    );
    assert_eq!(
        Buffer::from_text("a\n").lines(),
        ["a", ""],
        "a last newline leaves an empty last line"
    );
}

#[test]
fn the_revision_counts_text_changes_but_not_cursor_moves() {
    let mut buf = Buffer::from_text("abc");
    assert_eq!(buf.revision(), 0);
    buf.set_cursor(Pos { line: 0, col: 2 }, false);
    buf.edit_key(plain(KeyCode::Left), 10, "");
    buf.edit_key(ctrl('a'), 10, "");
    assert_eq!(buf.revision(), 0, "moving and selecting change no text");
    buf.insert("x");
    assert_eq!(buf.revision(), 1);
    buf.undo();
    buf.redo();
    assert_eq!(buf.revision(), 3, "undo and redo change the text too");
}

#[test]
fn the_lowest_changed_line_is_reported_once() {
    let mut buf = Buffer::from_text("a\nb\nc\nd");
    assert_eq!(buf.take_changed(), None);
    for line in [3, 1, 2] {
        buf.set_cursor(Pos { line, col: 0 }, false);
        buf.insert("!");
    }
    assert_eq!(buf.take_changed(), Some(1));
    assert_eq!(buf.take_changed(), None, "already taken");
    buf.undo();
    assert_eq!(buf.take_changed(), Some(2), "an undo changes text too");
}

#[test]
fn a_selection_is_in_order_whichever_way_it_was_made() {
    let mut buf = Buffer::from_text("one\ntwo");
    buf.set_cursor(Pos { line: 1, col: 2 }, false);
    buf.set_cursor(Pos { line: 0, col: 1 }, true);
    assert_eq!(
        buf.selection(),
        Some((Pos { line: 0, col: 1 }, Pos { line: 1, col: 2 }))
    );
    assert_eq!(buf.selected_text().as_deref(), Some("ne\ntw"));
    assert_eq!(
        buf.anchor,
        Some(Pos { line: 1, col: 2 }),
        "the anchor stays where it began"
    );
    buf.set_cursor(Pos { line: 1, col: 2 }, true);
    assert_eq!(
        (buf.selection(), buf.selected_text()),
        (None, None),
        "back at the anchor nothing is selected"
    );
    assert!(buf.anchor.is_some());
    buf.set_cursor(Pos { line: 1, col: 0 }, false);
    assert_eq!(buf.anchor, None, "a plain move drops the selection");
}

#[test]
fn positions_out_of_range_are_pulled_onto_the_text() {
    let mut buf = Buffer::from_text("ab\n日本");
    buf.set_cursor(Pos { line: 9, col: 99 }, false);
    assert_eq!(buf.cursor, Pos { line: 1, col: 6 });
    buf.set_cursor(Pos { line: 1, col: 4 }, false);
    assert_eq!(
        buf.cursor,
        Pos { line: 1, col: 3 },
        "never inside a character"
    );
    buf.set_cursor(Pos { line: 0, col: 5 }, false);
    assert_eq!(buf.cursor, Pos { line: 0, col: 2 });
}

#[test]
fn backspaces_in_a_row_undo_as_one_step_and_put_the_cursor_back() {
    let mut buf = Buffer::from_text("");
    typed(&mut buf, "abc");
    for _ in 0..3 {
        buf.edit_key(plain(KeyCode::Backspace), 10, "");
    }
    assert_eq!(buf.text(), "");
    assert!(buf.undo());
    assert_eq!(buf.text(), "abc", "all three come back at once");
    assert_eq!(buf.cursor, Pos { line: 0, col: 3 });
    assert!(buf.undo());
    assert_eq!(buf.text(), "");
    assert!(!buf.undo());
}

#[test]
fn each_delete_is_an_undo_step_of_its_own() {
    let mut buf = Buffer::from_text("abc");
    buf.edit_key(plain(KeyCode::Delete), 10, "");
    buf.edit_key(plain(KeyCode::Delete), 10, "");
    assert_eq!(buf.text(), "c");
    buf.undo();
    assert_eq!(buf.text(), "bc");
    buf.undo();
    assert_eq!(buf.text(), "abc");
    assert_eq!(buf.cursor, Pos::default());
}

#[test]
fn moving_the_cursor_between_keystrokes_starts_a_new_undo_step() {
    let mut buf = Buffer::from_text("");
    typed(&mut buf, "ab");
    buf.edit_key(plain(KeyCode::Left), 10, "");
    buf.edit_key(plain(KeyCode::Right), 10, "");
    typed(&mut buf, "cd");
    buf.undo();
    assert_eq!(buf.text(), "ab", "even back in the same place");
}

#[test]
fn a_new_edit_after_an_undo_drops_what_could_be_redone() {
    let mut buf = Buffer::from_text("");
    typed(&mut buf, "one");
    buf.undo();
    typed(&mut buf, "two");
    assert!(!buf.redo(), "the undone typing is gone");
    assert_eq!(buf.text(), "two");
}

#[test]
fn undo_puts_the_cursor_where_the_edit_began_and_redo_where_it_ended() {
    let mut buf = Buffer::from_text("hello world");
    buf.set_cursor(Pos { line: 0, col: 6 }, false);
    buf.set_cursor(Pos { line: 0, col: 11 }, true);
    buf.insert("there\nfriend");
    assert_eq!(buf.cursor, Pos { line: 1, col: 6 });
    buf.undo();
    assert_eq!(
        (buf.cursor, buf.selection()),
        (Pos { line: 0, col: 11 }, None),
        "the cursor comes back, the selection doesn't"
    );
    buf.redo();
    assert_eq!(buf.cursor, Pos { line: 1, col: 6 });
}

#[test]
fn the_undo_key_undoes_and_both_redo_keys_redo() {
    let mut buf = Buffer::from_text("");
    typed(&mut buf, "a b");
    assert_eq!(buf.edit_key(ctrl('z'), 10, ""), Outcome::Edited);
    assert_eq!(buf.text(), "a");
    buf.edit_key(ctrl('z'), 10, "");
    assert_eq!(buf.text(), "");
    let shift = KeyModifiers::CONTROL | KeyModifiers::SHIFT;
    buf.edit_key(with(KeyCode::Char('z'), shift), 10, "");
    assert_eq!(buf.text(), "a", "Ctrl+Shift+Z redoes");
    buf.edit_key(ctrl('y'), 10, "");
    assert_eq!(buf.text(), "a b", "so does Ctrl+Y");
}

#[test]
fn redoing_up_to_the_save_point_makes_the_buffer_clean_again() {
    let mut buf = Buffer::from_text("");
    typed(&mut buf, "ab");
    buf.mark_saved();
    buf.undo();
    assert!(buf.is_dirty());
    buf.redo();
    assert!(!buf.is_dirty(), "the text matches the file again");
}

#[test]
fn replacing_all_the_text_keeps_the_cursor_where_it_still_fits() {
    let mut buf = Buffer::from_text("hello\nworld");
    buf.set_cursor(Pos { line: 1, col: 5 }, false);
    buf.replace_all("hi");
    assert_eq!(
        (buf.text().as_str(), buf.cursor),
        ("hi", Pos { line: 0, col: 2 })
    );
    let mut buf = Buffer::from_text("abcd");
    buf.set_cursor(Pos { line: 0, col: 2 }, false);
    buf.replace_all("日");
    assert_eq!(buf.cursor, Pos::default(), "not inside a character");
    buf.undo();
    assert_eq!(buf.text(), "abcd", "in one undo step");
}

#[test]
fn a_range_past_the_end_is_cut_back_to_the_text_before_it_is_replaced() {
    let mut buf = Buffer::from_text("abc\ndef");
    buf.replace_range(Pos { line: 0, col: 2 }, Pos { line: 9, col: 9 }, "X");
    assert_eq!(buf.text(), "abX");
    assert_eq!(buf.selected_text().as_deref(), Some("X"));
}

#[test]
fn typing_over_a_selection_replaces_it_in_an_undo_step_of_its_own() {
    let mut buf = Buffer::from_text("");
    typed(&mut buf, "abc");
    buf.set_cursor(Pos { line: 0, col: 1 }, false);
    buf.set_cursor(Pos { line: 0, col: 3 }, true);
    typed(&mut buf, "XY");
    assert_eq!(buf.text(), "aXY");
    buf.undo();
    assert_eq!(buf.text(), "abc", "the replaced text comes back");
}

#[test]
fn left_and_right_cross_line_ends_and_stop_at_the_ends_of_the_text() {
    let mut buf = Buffer::from_text("ab\ncd");
    buf.edit_key(plain(KeyCode::Left), 10, "");
    assert_eq!(buf.cursor, Pos::default(), "nothing before the start");
    buf.set_cursor(Pos { line: 0, col: 2 }, false);
    buf.edit_key(plain(KeyCode::Right), 10, "");
    assert_eq!(buf.cursor, Pos { line: 1, col: 0 });
    buf.edit_key(plain(KeyCode::Left), 10, "");
    assert_eq!(buf.cursor, Pos { line: 0, col: 2 });
    buf.set_cursor(Pos { line: 1, col: 2 }, false);
    assert_eq!(buf.edit_key(plain(KeyCode::Right), 10, ""), Outcome::Moved);
    assert_eq!(buf.cursor, Pos { line: 1, col: 2 }, "nothing after the end");
}

#[test]
fn arrows_step_over_whole_graphemes() {
    let family = "👨\u{200d}👩\u{200d}👧";
    let text = format!("a{family}e\u{301}b");
    let mut buf = Buffer::from_text(&text);
    let mut stops = Vec::new();
    for _ in 0..4 {
        buf.edit_key(plain(KeyCode::Right), 10, "");
        stops.push(buf.cursor.col);
    }
    let after_family = 1 + family.len();
    assert_eq!(stops, [1, after_family, after_family + 3, text.len()]);
    buf.edit_key(plain(KeyCode::Left), 10, "");
    buf.edit_key(plain(KeyCode::Left), 10, "");
    assert_eq!(buf.cursor.col, after_family);
    buf.edit_key(plain(KeyCode::Left), 10, "");
    assert_eq!(buf.cursor.col, 1, "the whole family in one step back");
}

#[test]
fn word_motion_crosses_lines_and_jumps_runs_of_spaces() {
    let ctrl_key = |code| with(code, KeyModifiers::CONTROL);
    let mut buf = Buffer::from_text("foo   bar\n  baz");
    buf.set_cursor(Pos { line: 0, col: 9 }, false);
    buf.edit_key(ctrl_key(KeyCode::Left), 10, "");
    assert_eq!(buf.cursor.col, 6);
    buf.edit_key(ctrl_key(KeyCode::Left), 10, "");
    assert_eq!(
        buf.cursor.col, 0,
        "the spaces and the word before them in one jump"
    );
    buf.set_cursor(Pos { line: 0, col: 9 }, false);
    buf.edit_key(ctrl_key(KeyCode::Right), 10, "");
    assert_eq!(
        buf.cursor,
        Pos { line: 1, col: 0 },
        "the end of a line goes on to the next"
    );
    buf.edit_key(ctrl_key(KeyCode::Right), 10, "");
    assert_eq!(
        buf.cursor,
        Pos { line: 1, col: 2 },
        "an indent is a run of its own"
    );
    buf.set_cursor(Pos { line: 1, col: 0 }, false);
    buf.edit_key(ctrl_key(KeyCode::Left), 10, "");
    assert_eq!(
        buf.cursor,
        Pos { line: 0, col: 9 },
        "the start of a line goes back to the end of the one before"
    );
}

#[test]
fn ctrl_arrows_treat_letters_of_any_script_as_words() {
    let mut buf = Buffer::from_text("日本語 café+x");
    let mut stops = Vec::new();
    for _ in 0..3 {
        buf.edit_key(with(KeyCode::Right, KeyModifiers::CONTROL), 10, "");
        stops.push(buf.cursor.col);
    }
    assert_eq!(
        stops,
        ["日本語 ".len(), "日本語 café".len(), "日本語 café+".len()]
    );
}

#[test]
fn up_and_down_past_the_ends_go_to_the_start_and_the_end() {
    let mut buf = Buffer::from_text("abc\ndef");
    buf.set_cursor(Pos { line: 0, col: 2 }, false);
    buf.edit_key(plain(KeyCode::Up), 10, "");
    assert_eq!(buf.cursor, Pos::default());
    buf.set_cursor(Pos { line: 1, col: 1 }, false);
    buf.edit_key(plain(KeyCode::Down), 10, "");
    assert_eq!(buf.cursor, Pos { line: 1, col: 3 });
}

#[test]
fn the_column_is_kept_across_short_lines_until_a_sideways_move() {
    let mut buf = Buffer::from_text("abcdef\nab\nabcdef\nabcdef");
    buf.set_cursor(Pos { line: 0, col: 5 }, false);
    buf.edit_key(plain(KeyCode::Down), 10, "");
    assert_eq!(buf.cursor, Pos { line: 1, col: 2 });
    buf.edit_key(plain(KeyCode::Down), 10, "");
    assert_eq!(
        buf.cursor,
        Pos { line: 2, col: 5 },
        "back to the column it came from"
    );
    buf.edit_key(plain(KeyCode::Left), 10, "");
    buf.edit_key(plain(KeyCode::Down), 10, "");
    assert_eq!(
        buf.cursor,
        Pos { line: 3, col: 4 },
        "a sideways move sets a new column"
    );
}

#[test]
fn page_keys_move_a_page_and_shift_selects_on_the_way() {
    let text: Vec<String> = (0..30).map(|i| i.to_string()).collect();
    let mut buf = Buffer::from_text(&text.join("\n"));
    buf.edit_key(plain(KeyCode::PageDown), 10, "");
    assert_eq!(buf.cursor.line, 10);
    buf.edit_key(with(KeyCode::PageDown, KeyModifiers::SHIFT), 10, "");
    assert_eq!(
        buf.selection(),
        Some((Pos { line: 10, col: 0 }, Pos { line: 20, col: 0 }))
    );
    buf.edit_key(plain(KeyCode::PageDown), 0, "");
    assert_eq!(
        (buf.cursor.line, buf.selection()),
        (21, None),
        "a page of no rows still moves a line"
    );
    buf.edit_key(plain(KeyCode::PageUp), 100, "");
    assert_eq!(buf.cursor, Pos::default());
}

#[test]
fn home_jumps_between_the_indent_and_the_start_of_the_line() {
    let mut buf = Buffer::from_text("    code\nnext");
    buf.set_cursor(Pos { line: 0, col: 6 }, false);
    let mut stops = Vec::new();
    for _ in 0..3 {
        buf.edit_key(plain(KeyCode::Home), 10, "");
        stops.push(buf.cursor.col);
    }
    assert_eq!(stops, [4, 0, 4]);
    buf.edit_key(with(KeyCode::End, KeyModifiers::SHIFT), 10, "");
    assert_eq!(buf.selected_text().as_deref(), Some("code"));
    buf.edit_key(with(KeyCode::End, KeyModifiers::CONTROL), 10, "");
    assert_eq!(
        (buf.cursor, buf.selection()),
        (Pos { line: 1, col: 4 }, None)
    );
    let both = KeyModifiers::CONTROL | KeyModifiers::SHIFT;
    buf.edit_key(with(KeyCode::Home, both), 10, "");
    assert_eq!(buf.selected_text().as_deref(), Some("    code\nnext"));
}

#[test]
fn plain_arrows_collapse_a_selection_to_its_ends() {
    let mut buf = Buffer::from_text("abcdef");
    buf.set_cursor(Pos { line: 0, col: 4 }, false);
    buf.set_cursor(Pos { line: 0, col: 1 }, true);
    buf.edit_key(plain(KeyCode::Right), 10, "");
    assert_eq!(
        (buf.cursor.col, buf.selection()),
        (4, None),
        "Right goes to the end of the selection, no further"
    );
    buf.set_cursor(Pos { line: 0, col: 2 }, true);
    buf.edit_key(plain(KeyCode::Left), 10, "");
    assert_eq!((buf.cursor.col, buf.selection()), (2, None));
    buf.edit_key(with(KeyCode::Left, KeyModifiers::SHIFT), 10, "");
    assert_eq!(buf.selected_text().as_deref(), Some("b"));
}

#[test]
fn ctrl_backspace_and_ctrl_delete_remove_a_word() {
    let mut buf = Buffer::from_text("let foo = bar;");
    buf.set_cursor(Pos { line: 0, col: 7 }, false);
    buf.edit_key(with(KeyCode::Backspace, KeyModifiers::CONTROL), 10, "");
    assert_eq!(buf.text(), "let  = bar;");
    buf.edit_key(ctrl('h'), 10, "");
    assert_eq!(
        buf.text(),
        " = bar;",
        "Ctrl+H, which many terminals send for Ctrl+Backspace"
    );
    buf.edit_key(with(KeyCode::Delete, KeyModifiers::CONTROL), 10, "");
    assert_eq!(buf.text(), "= bar;");
}

#[test]
fn deletes_at_the_edges_join_lines_or_do_nothing() {
    let mut buf = Buffer::from_text("ab\ncd");
    assert_eq!(
        buf.edit_key(plain(KeyCode::Backspace), 10, ""),
        Outcome::Edited
    );
    assert_eq!(buf.text(), "ab\ncd", "nothing before the start");
    assert!(!buf.undo(), "and no undo step for it");
    buf.set_cursor(Pos { line: 0, col: 2 }, false);
    buf.edit_key(plain(KeyCode::Delete), 10, "");
    assert_eq!(buf.text(), "abcd");
    buf.set_cursor(Pos { line: 0, col: 4 }, false);
    buf.edit_key(plain(KeyCode::Delete), 10, "");
    assert_eq!(buf.text(), "abcd", "nothing after the end");
}

#[test]
fn any_delete_key_removes_just_the_selection() {
    for code in [KeyCode::Backspace, KeyCode::Delete] {
        for modifiers in [KeyModifiers::NONE, KeyModifiers::CONTROL] {
            let mut buf = Buffer::from_text("one two three");
            buf.set_cursor(Pos { line: 0, col: 4 }, false);
            buf.set_cursor(Pos { line: 0, col: 8 }, true);
            buf.edit_key(with(code, modifiers), 10, "");
            assert_eq!(buf.text(), "one three", "{code:?} with {modifiers:?}");
        }
    }
}

#[test]
fn enter_splits_the_line_and_carries_only_the_indent_before_the_cursor() {
    let mut buf = Buffer::from_text("ab");
    buf.set_cursor(Pos { line: 0, col: 1 }, false);
    buf.edit_key(plain(KeyCode::Enter), 10, "");
    assert_eq!(
        (buf.text().as_str(), buf.cursor),
        ("a\nb", Pos { line: 1, col: 0 })
    );
    let mut buf = Buffer::from_text("    code");
    buf.set_cursor(Pos { line: 0, col: 2 }, false);
    buf.edit_key(plain(KeyCode::Enter), 10, "");
    assert_eq!(
        (buf.text().as_str(), buf.cursor),
        ("  \n    code", Pos { line: 1, col: 2 })
    );
    let mut buf = Buffer::from_text("\tx = 1");
    buf.edit_key(plain(KeyCode::End), 10, "");
    buf.edit_key(plain(KeyCode::Enter), 10, "");
    assert_eq!(buf.text(), "\tx = 1\n\t", "a tab indent stays a tab");
}

#[test]
fn tab_inserts_a_tab_in_files_indented_with_tabs_and_spaces_to_the_next_stop_elsewhere() {
    let mut buf = Buffer::from_text("ab");
    buf.edit_key(plain(KeyCode::End), 10, "");
    buf.edit_key(plain(KeyCode::Tab), 10, "");
    assert_eq!(buf.text(), "ab  ");
    let mut buf = Buffer::from_text("\tindented\nab");
    buf.set_cursor(Pos { line: 1, col: 2 }, false);
    buf.edit_key(plain(KeyCode::Tab), 10, "");
    assert_eq!(buf.text(), "\tindented\nab\t");
    // Only the first 200 lines say how a file is indented.
    let late = format!("{}\tlate", "x\n".repeat(200));
    let mut buf = Buffer::from_text(&late);
    buf.edit_key(plain(KeyCode::Tab), 10, "");
    assert!(buf.text().starts_with("    x\n"), "{:?}", &buf.text()[..8]);
}

#[test]
fn indenting_a_selection_skips_empty_lines_and_a_line_it_only_touches() {
    let mut buf = Buffer::from_text("a\n\nb\nc");
    buf.set_cursor(Pos { line: 3, col: 0 }, true);
    buf.edit_key(plain(KeyCode::Tab), 10, "");
    assert_eq!(buf.text(), "    a\n\n    b\nc");
    assert_eq!(
        buf.selection(),
        Some((Pos::default(), Pos { line: 2, col: 5 })),
        "the lines stay selected"
    );
    buf.undo();
    assert_eq!(buf.text(), "a\n\nb\nc", "in one undo step");
}

#[test]
fn shift_tab_takes_away_one_indent_or_what_spaces_there_are() {
    let mut buf = Buffer::from_text("        eight\n  two\nnone");
    buf.edit_key(ctrl('a'), 10, "");
    buf.edit_key(plain(KeyCode::BackTab), 10, "");
    assert_eq!(buf.text(), "    eight\ntwo\nnone");
    let mut buf = Buffer::from_text("\t\tdeep\n\tone");
    buf.edit_key(ctrl('a'), 10, "");
    buf.edit_key(plain(KeyCode::BackTab), 10, "");
    assert_eq!(buf.text(), "\tdeep\none");
    // Without a selection it is the cursor's line, and a line with no indent stays as it is.
    let mut buf = Buffer::from_text("    a\nb");
    buf.set_cursor(Pos { line: 1, col: 0 }, false);
    buf.edit_key(plain(KeyCode::BackTab), 10, "");
    assert_eq!(buf.text(), "    a\nb");
    assert!(!buf.undo(), "no change, so no undo step");
}

#[test]
fn copy_takes_the_selection_or_the_whole_line_and_changes_nothing() {
    let mut buf = Buffer::from_text("one\ntwo");
    buf.set_cursor(Pos { line: 1, col: 1 }, false);
    assert_eq!(
        buf.edit_key(ctrl('c'), 10, ""),
        Outcome::Copied("two\n".into())
    );
    buf.set_cursor(Pos { line: 0, col: 1 }, true);
    assert_eq!(
        buf.edit_key(ctrl('c'), 10, ""),
        Outcome::Copied("ne\nt".into())
    );
    assert_eq!((buf.text().as_str(), buf.revision()), ("one\ntwo", 0));
}

#[test]
fn cutting_the_last_or_only_line_leaves_no_stray_line_behind() {
    let mut buf = Buffer::from_text("one\ntwo");
    buf.set_cursor(Pos { line: 1, col: 0 }, false);
    assert_eq!(
        buf.edit_key(ctrl('x'), 10, ""),
        Outcome::Copied("two\n".into())
    );
    assert_eq!(
        (buf.text().as_str(), buf.cursor),
        ("one", Pos { line: 0, col: 3 })
    );
    assert_eq!(
        buf.edit_key(ctrl('x'), 10, ""),
        Outcome::Copied("one\n".into())
    );
    assert_eq!(buf.text(), "", "the only line is emptied");
    buf.undo();
    buf.undo();
    assert_eq!(buf.text(), "one\ntwo");
}

#[test]
fn cutting_a_selection_takes_only_the_selection() {
    let mut buf = Buffer::from_text("abc\ndef");
    buf.set_cursor(Pos { line: 0, col: 1 }, false);
    buf.set_cursor(Pos { line: 1, col: 1 }, true);
    assert_eq!(
        buf.edit_key(ctrl('x'), 10, ""),
        Outcome::Copied("bc\nd".into())
    );
    assert_eq!(buf.text(), "aef");
}

#[test]
fn paste_replaces_the_selection_and_an_empty_clipboard_pastes_nothing() {
    let mut buf = Buffer::from_text("hello world");
    buf.set_cursor(Pos { line: 0, col: 6 }, false);
    buf.set_cursor(Pos { line: 0, col: 11 }, true);
    buf.edit_key(ctrl('v'), 10, "there\nfriend");
    assert_eq!(
        (buf.text().as_str(), buf.cursor),
        ("hello there\nfriend", Pos { line: 1, col: 6 })
    );
    let revision = buf.revision();
    assert_eq!(buf.edit_key(ctrl('v'), 10, ""), Outcome::Edited);
    assert_eq!(buf.revision(), revision, "nothing to paste");
}

#[test]
fn select_all_selects_everything_and_unknown_keys_are_left_alone() {
    let mut buf = Buffer::from_text("a\nbc");
    assert_eq!(buf.edit_key(ctrl('a'), 10, ""), Outcome::Moved);
    assert_eq!(buf.selected_text().as_deref(), Some("a\nbc"));
    let alt = KeyModifiers::ALT;
    for key in [
        with(KeyCode::Char('x'), alt),
        with(KeyCode::Left, alt),
        with(KeyCode::Char('z'), KeyModifiers::CONTROL | alt),
        ctrl('q'),
        plain(KeyCode::F(5)),
        plain(KeyCode::Esc),
    ] {
        assert_eq!(buf.edit_key(key, 10, ""), Outcome::Ignored, "{key:?}");
    }
    assert_eq!(buf.text(), "a\nbc");
    assert_eq!(
        buf.selected_text().as_deref(),
        Some("a\nbc"),
        "nothing moved"
    );
}

#[test]
fn a_double_click_selects_a_run_of_one_kind_of_character() {
    let mut buf = Buffer::from_text("naïve   x_1+=y");
    let mut word = |col| {
        buf.select_word(Pos { line: 0, col });
        (
            buf.selected_text(),
            buf.anchor.map(|a| a.col),
            buf.cursor.col,
        )
    };
    let run = |text: &str, start, end| (Some(text.to_owned()), Some(start), end);
    assert_eq!(word(2), run("naïve", 0, 6), "accented letters are letters");
    assert_eq!(word(7), run("   ", 6, 9));
    assert_eq!(word(10), run("x_1", 9, 12));
    assert_eq!(word(13), run("+=", 12, 14));
    assert_eq!(word(99), run("y", 14, 15), "past the end: the last run");
}

#[test]
fn find_matches_the_query_as_plain_text_not_as_a_pattern() {
    let mut buf = Buffer::from_text("axb a.b (x)");
    assert!(buf.find("a.b", true));
    assert_eq!(
        buf.selection(),
        Some((Pos { line: 0, col: 4 }, Pos { line: 0, col: 7 })),
        "the dot is only a dot"
    );
    assert!(buf.find("(x)", true));
    assert_eq!(buf.selected_text().as_deref(), Some("(x)"));
    assert!(!buf.find("a+b", true));
    assert_eq!(
        buf.selected_text().as_deref(),
        Some("(x)"),
        "a failed find keeps the selection"
    );
    let re = literal_regex("a.b").unwrap();
    assert!(re.is_match("xA.By") && !re.is_match("axb"));
    let re = literal_regex("A.b").unwrap();
    assert!(
        re.is_match("A.b") && !re.is_match("a.b"),
        "an uppercase letter makes it match case"
    );
}

#[test]
fn repeated_finds_step_through_the_matches_on_one_line_both_ways() {
    let mut buf = Buffer::from_text("x a x b x");
    let mut starts = |forward| {
        (0..4)
            .map(|_| {
                assert!(buf.find("x", forward));
                buf.selection().unwrap().0.col
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(starts(true), [0, 4, 8, 0], "wraps around to the first");
    assert_eq!(starts(false), [8, 4, 0, 8], "and backwards to the last");
}

#[test]
fn find_from_inside_a_match_skips_it_both_ways() {
    let mut buf = Buffer::from_text("foo\nbar foo\nfoo");
    buf.set_cursor(Pos { line: 1, col: 5 }, false);
    assert!(buf.find("foo", false));
    assert_eq!(buf.selection().unwrap().0, Pos { line: 0, col: 0 });
    buf.set_cursor(Pos { line: 1, col: 5 }, false);
    assert!(buf.find("foo", true));
    assert_eq!(buf.selection().unwrap().0, Pos { line: 2, col: 0 });
}

#[test]
fn a_lowercase_query_ignores_case_outside_ascii_too() {
    let mut buf = Buffer::from_text("ÉCOLE école");
    assert!(buf.find("école", true));
    assert_eq!(buf.selected_text().as_deref(), Some("ÉCOLE"));
    assert!(
        !buf.find("École", true),
        "an uppercase letter makes it match case"
    );
}

#[test]
fn loading_tells_crlf_files_from_lf_and_mixed_ones() {
    let dir = temp_dir("load-endings");
    let load = |bytes: &str| load_text(&file(&dir, "f", bytes)).unwrap();
    assert_eq!(load("a\r\nb\r\n"), ("a\nb\n".to_owned(), true));
    assert_eq!(load("a\nb"), ("a\nb".to_owned(), false));
    assert_eq!(
        load("a\r\nb\n"),
        ("a\r\nb\n".to_owned(), false),
        "a mixed file keeps its stray \\r as text"
    );
    assert_eq!(load("one line"), ("one line".to_owned(), false));
    assert_eq!(load(""), (String::new(), false));
    assert_eq!(
        load("old\rmac"),
        ("old\rmac".to_owned(), false),
        "a lone \\r doesn't end a line"
    );
}

#[test]
fn a_missing_or_huge_file_is_refused_with_a_reason() {
    let dir = temp_dir("load-refused");
    let missing = load_text(&dir.join("missing")).unwrap_err();
    assert!(missing.contains("No such file"), "{missing}");
    let huge = dir.join("huge.txt");
    // Sparse, so it takes no room on the disk.
    (fs::File::create(&huge).unwrap())
        .set_len(MAX_FILE_BYTES + 1)
        .unwrap();
    assert_eq!(load_text(&huge).unwrap_err(), "too large to edit (64 MB)");
}

#[test]
fn writing_a_new_file_creates_it_and_a_failed_write_leaves_no_temp_file() {
    let dir = temp_dir("write-fail");
    let new = dir.join("new.txt");
    write_atomic(&new, b"hi").unwrap();
    assert_eq!(fs::read(&new).unwrap(), b"hi");
    // A folder can't be replaced by a file: the write fails and cleans up after itself.
    let folder = dir.join("folder");
    fs::create_dir(&folder).unwrap();
    file(&folder, "inside", "x");
    assert!(write_atomic(&folder, b"x").is_err());
    let mut names: Vec<String> = (fs::read_dir(&dir).unwrap())
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["folder", "new.txt"]);
    assert!(
        write_atomic(&dir.join("gone").join("x.txt"), b"x").is_err(),
        "no folder to write in"
    );
    assert_eq!(
        write_atomic(Path::new("/"), b"x").unwrap_err().to_string(),
        "not a file path"
    );
}

#[test]
fn a_crlf_file_saves_and_compares_with_its_own_line_endings() {
    let mut doc = Doc::new(None, "a\nb", true);
    assert_eq!(doc.contents(), "a\r\nb");
    doc.set_base(Some("a\r\nc"), Some("abc".into()));
    assert_eq!(doc.base, Some(vec!["a".to_owned(), "c".to_owned()]));
    assert_eq!(doc.base_head.as_deref(), Some("abc"));
    assert!(doc.marks_stale, "the gutter is worked out again");
    assert_eq!(Doc::new(None, "a\nb", false).contents(), "a\nb");
}

#[test]
fn a_tab_title_says_what_the_tab_holds() {
    let mut doc = Doc::new(None, "", false);
    assert_eq!(doc.title(), "untitled");
    doc.buf.insert("x");
    assert_eq!(doc.title(), "untitled ●", "unsaved changes");
    let mut doc = Doc::new(Some(PathBuf::from("/p/src/main.rs")), "", false);
    assert_eq!(doc.title(), "main.rs");
    doc.proposal = Some(Proposal {
        client: 1,
        tab: "t".into(),
        call: serde_json::Value::Null,
    });
    doc.buf.insert("x");
    assert_eq!(
        doc.title(),
        "main.rs (proposed)",
        "a proposal says so, changed or not"
    );
    doc.view = Some("diff: main.rs".into());
    assert_eq!(doc.title(), "diff: main.rs");
}

#[test]
fn files_are_highlighted_by_name_then_by_first_line_then_as_plain_text() {
    let name =
        |path: Option<&str>, first: &str| syntax_for(path.map(Path::new), first).name.as_str();
    assert_eq!(name(Some("bin/tool"), "#!/usr/bin/env python3"), "Python");
    assert_eq!(name(None, "#!/bin/bash"), "Bourne Again Shell (bash)");
    assert_eq!(name(Some("Makefile"), ""), "Makefile");
    assert_eq!(name(Some("notes.unknownext"), "hello"), "Plain Text");
    assert_eq!(name(None, ""), "Plain Text");
    let token = |token| syntax_for_token(token).name.as_str();
    for alias in ["shell", "console", "shellsession"] {
        assert_eq!(token(alias), "Bourne Again Shell (bash)", "{alias}");
    }
    assert_eq!(token("json5"), "JSON");
    assert_eq!(token("no-such-language"), "Plain Text");
}

#[test]
fn the_themes_base16_colors_become_the_terminals_own() {
    let color = |r, g, b| ansi(syntect::highlighting::Color { r, g, b, a: 0xff });
    for ((r, g, b), expected) in [
        ((0xc0, 0xc5, 0xce), Color::Reset),
        ((0x65, 0x73, 0x7e), Color::DarkGray),
        ((0x4f, 0x5b, 0x66), Color::DarkGray),
        ((0xbf, 0x61, 0x6a), Color::Red),
        ((0xd0, 0x87, 0x70), Color::LightRed),
        ((0xab, 0x79, 0x67), Color::LightRed),
        ((0xeb, 0xcb, 0x8b), Color::Yellow),
        ((0xa3, 0xbe, 0x8c), Color::Green),
        ((0x96, 0xb5, 0xb4), Color::Cyan),
        ((0x8f, 0xa1, 0xb3), Color::Blue),
        ((0xb4, 0x8e, 0xad), Color::Magenta),
        ((0xef, 0xf1, 0xf5), Color::White),
        ((1, 2, 3), Color::Rgb(1, 2, 3)),
    ] {
        assert_eq!(color(r, g, b), expected, "{r:x} {g:x} {b:x}");
    }
}

#[test]
fn font_styles_become_modifiers() {
    use syntect::highlighting::{Color as Rgba, Style as Styled};
    let red = Rgba {
        r: 0xbf,
        g: 0x61,
        b: 0x6a,
        a: 0xff,
    };
    let style = |font_style| {
        to_style(Styled {
            foreground: red,
            background: Rgba::BLACK,
            font_style,
        })
    };
    assert_eq!(style(FontStyle::empty()), Style::new().fg(Color::Red));
    let all = FontStyle::BOLD | FontStyle::ITALIC | FontStyle::UNDERLINE;
    let modifiers = Modifier::BOLD | Modifier::ITALIC | Modifier::UNDERLINED;
    assert_eq!(
        style(all),
        Style::new().fg(Color::Red).add_modifier(modifiers)
    );
}

#[test]
fn highlighting_parses_only_the_lines_asked_for_and_leaves_long_lines_plain() {
    let mut lines: Vec<String> = (0..20).map(|i| format!("let x{i} = {i};")).collect();
    lines[5] = format!("let s = \"{}\";", "a".repeat(MAX_HIGHLIGHT_LINE));
    let mut hl = Highlight::new(syntax_for_token("rs"));
    hl.prepare(&lines, 2, 8);
    assert_eq!(
        hl.cache.keys().copied().collect::<Vec<_>>(),
        (0..8).collect::<Vec<_>>(),
        "from the top of the file down to the last line shown"
    );
    assert!(hl.cache[&5].is_empty(), "a very long line is drawn plain");
    assert!(hl.cache[&4].len() > 1, "a short line has colors");
    assert_eq!(
        hl.cache[&4].last().unwrap().0,
        lines[4].len(),
        "the runs end at the end of the line, not after its newline"
    );
    hl.prepare(&lines, 15, 99);
    assert_eq!(hl.cache.len(), 20, "no further than the last line");
    hl.invalidate(10);
    assert_eq!(
        hl.cache.keys().max(),
        Some(&9),
        "lines above an edit keep their colors"
    );
}

#[test]
fn render_line_colors_by_runs_and_joins_neighbours_of_one_style() {
    let (red, blue) = (Style::new().fg(Color::Red), Style::new().fg(Color::Blue));
    let line = render_line("abcd", &[(1, red), (4, blue)], None, 0, 10);
    assert_eq!(spans_of(&line), [span("a", red), span("bcd", blue)]);
    let line = render_line("a\u{7}", &[], None, 0, 10);
    assert_eq!(
        spans_of(&line),
        [
            span("a", Style::new()),
            span("·", Style::new().fg(Color::DarkGray))
        ],
        "a control character is a dim dot"
    );
}

#[test]
fn render_line_reverses_the_selection_and_marks_one_that_runs_on() {
    let reversed = Style::new().add_modifier(SELECTED);
    let line = render_line("abcd", &[], Some((1, 3)), 0, 10);
    assert_eq!(
        spans_of(&line),
        [
            span("a", Style::new()),
            span("bc", reversed),
            span("d", Style::new())
        ]
    );
    // A selection that goes on past the end of the line shows one more selected cell.
    let line = render_line("ab", &[], Some((1, usize::MAX)), 0, 10);
    assert_eq!(
        spans_of(&line),
        [span("a", Style::new()), span("b ", reversed)]
    );
    let line = render_line("", &[], Some((0, usize::MAX)), 0, 10);
    assert_eq!(
        spans_of(&line),
        [span(" ", reversed)],
        "so an empty line in a selection shows"
    );
    let line = render_line("ab", &[], Some((0, usize::MAX)), 5, 10);
    assert!(
        spans_of(&line).is_empty(),
        "unless its end is scrolled out of view"
    );
}

#[test]
fn render_line_clips_tabs_and_wide_characters_at_the_edges() {
    let shown = |line, x, width| text_of(&render_line(line, &[], None, x, width));
    assert_eq!(
        shown("日本語", 0, 3),
        "日 ",
        "half a wide character is blank"
    );
    assert_eq!(shown("\tx", 2, 10), "  x", "so is half a tab");
    assert_eq!(shown("abc", 5, 10), "", "scrolled past the end");
    assert_eq!(shown("abcdef", 2, 2), "cd");
}

#[test]
fn file_kinds_come_from_the_extension_in_any_case() {
    let kind = |name: &str| kind_of(Path::new(name));
    assert_eq!(kind("README.md"), Some(Kind::Markdown));
    assert_eq!(kind("notes.MARKDOWN"), Some(Kind::Markdown));
    assert_eq!(kind("logo.svg"), Some(Kind::Svg));
    assert_eq!(kind("paper.PDF"), Some(Kind::Pdf));
    assert_eq!(kind("clip.webm"), Some(Kind::Video));
    assert_eq!(kind("photo.JPEG"), Some(Kind::Image));
    assert_eq!(kind("main.rs"), None);
    assert_eq!(kind("Makefile"), None);
    assert_eq!(kind(".md"), None, "a file named .md has no extension");
}

#[test]
fn only_markdown_and_svg_switch_between_a_preview_and_their_text() {
    let mut doc = Doc::new(None, "", false);
    assert!(!doc.switches() && !doc.previewing() && !doc.textless());
    for (kind, switches, textless) in [
        (Kind::Markdown, true, false),
        (Kind::Svg, true, false),
        (Kind::Image, false, true),
        (Kind::Pdf, false, true),
        (Kind::Video, false, true),
    ] {
        doc.kind = Some(kind);
        doc.look = Look::Code;
        assert_eq!(
            (doc.switches(), doc.textless()),
            (switches, textless),
            "{kind:?}"
        );
        assert_eq!(
            doc.previewing(),
            textless,
            "in Code, only {kind:?} without text still shows a picture"
        );
        doc.look = Look::Preview;
        assert!(doc.previewing(), "{kind:?}");
    }
}

#[test]
fn pictures_take_the_place_of_their_alt_text_and_missing_ones_keep_it() {
    let dir = temp_dir("figures-direct");
    image::RgbaImage::new(40, 40)
        .save(dir.join("dot.png"))
        .unwrap();
    let lines: Vec<Line<'static>> = ["top", "▣ Dot", "mid", "▣ Gone", "end"]
        .into_iter()
        .map(Line::from)
        .collect();
    let image = |lines, src: &str| markdown::Image {
        lines,
        src: src.to_owned(),
        width: None,
    };
    let images = vec![image(1..2, "dot.png?raw=1#top"), image(3..4, "gone.png")];
    let Drawn::Lines(out, shown) = figures(lines, images, &dir, 40) else {
        panic!("a page of lines");
    };
    // 40 pixels in cells of 10 × 20 make 4 × 2 cells, on two blank lines.
    let texts: Vec<String> = out.iter().map(text_of).collect();
    assert_eq!(texts, ["top", "", "", "mid", "▣ Gone", "end"]);
    let placed: Vec<_> = shown.iter().map(|f| (f.line, f.size)).collect();
    assert_eq!(placed, [(1, ratatui::layout::Size::new(4, 2))]);
}

#[test]
fn opening_a_file_twice_switches_to_its_tab() {
    let dir = temp_dir("open-twice");
    let (a, b) = (file(&dir, "a.txt", "a"), file(&dir, "b.txt", "b"));
    let mut editor = Editor::default();
    editor.open(&a).unwrap();
    editor.open(&b).unwrap();
    editor.open(&a).unwrap();
    assert_eq!((editor.docs.len(), editor.active), (2, 0));
    assert!(editor.open(&dir.join("missing.txt")).is_err());
    assert_eq!(
        editor.open(&dir).unwrap_err(),
        "not a regular file",
        "a folder isn't opened as text"
    );
    assert_eq!(
        (editor.docs.len(), editor.active),
        (2, 0),
        "a file that can't open adds no tab"
    );
}

#[test]
fn closed_tabs_reopen_last_first_at_their_cursor() {
    let dir = temp_dir("reopen");
    let paths: Vec<PathBuf> = ["a", "b", "c"]
        .iter()
        .map(|name| file(&dir, &format!("{name}.txt"), "one\ntwo\n"))
        .collect();
    let mut editor = Editor::default();
    for path in &paths {
        editor.open(path).unwrap();
    }
    editor.go_to(1, |_| 2);
    editor.close(2);
    assert_eq!(editor.active, 1, "the tab before the last takes its place");
    editor.close(0);
    editor.close(9);
    let titles = |editor: &Editor| editor.docs.iter().map(Doc::title).collect::<Vec<_>>();
    assert_eq!(
        titles(&editor),
        ["b.txt"],
        "a tab that isn't there closes nothing"
    );
    assert!(editor.reopen());
    assert_eq!(editor.docs[editor.active].title(), "a.txt");
    assert!(editor.reopen());
    let doc = &editor.docs[editor.active];
    assert_eq!(
        (doc.title(), doc.buf.cursor),
        ("c.txt".to_owned(), Pos { line: 1, col: 2 })
    );
    assert!(!editor.reopen(), "nothing left to reopen");
}

#[test]
fn reopening_skips_files_gone_or_open_again_and_tabs_with_no_file() {
    let dir = temp_dir("reopen-skips");
    let (a, b) = (file(&dir, "a.txt", "a"), file(&dir, "b.txt", "b"));
    let mut editor = Editor::default();
    editor.open(&a).unwrap();
    editor.open(&b).unwrap();
    editor.close(1);
    editor.close(0);
    fs::remove_file(&a).unwrap();
    editor.open(&b).unwrap();
    editor.new_untitled();
    editor.close(1);
    editor.open_view("diff".into(), "+x");
    editor.close(1);
    assert!(
        !editor.reopen(),
        "b is open, a is gone, the rest had no file"
    );
    assert_eq!(editor.docs.len(), 1);
}

#[test]
fn cycling_through_tabs_wraps_both_ways() {
    let mut editor = Editor::default();
    editor.cycle(1);
    assert_eq!(editor.active, 0, "no tabs, nothing to do");
    for _ in 0..3 {
        editor.new_untitled();
    }
    editor.active = 0;
    let mut visits = Vec::new();
    for delta in [-1, 1, 7, -5] {
        editor.cycle(delta);
        visits.push(editor.active);
    }
    assert_eq!(visits, [2, 0, 1, 2]);
}

#[test]
fn moving_a_tab_shows_it_and_drops_a_suggestion_that_knew_its_place() {
    let mut editor = Editor::default();
    for text in ["a", "b", "c"] {
        editor.new_untitled();
        editor.paste(text);
    }
    let doc = &editor.docs[2];
    editor.ghost = Some(Ghost {
        doc: 2,
        revision: doc.buf.revision(),
        at: doc.buf.cursor,
        text: "!".into(),
    });
    editor.move_tab(2, 0);
    let texts: Vec<String> = editor.docs.iter().map(|doc| doc.buf.text()).collect();
    assert_eq!(texts, ["c", "a", "b"]);
    assert_eq!(editor.active, 0);
    assert!(editor.ghost.is_none());
}

#[test]
fn duplicating_a_file_copies_it_beside_itself_with_its_unsaved_changes() {
    let dir = temp_dir("duplicate");
    let path = file(&dir, "notes.txt", "one\r\ntwo\r\n");
    let mut editor = Editor::default();
    editor.open(&path).unwrap();
    let copy = editor.duplicate().unwrap().unwrap();
    assert_eq!(copy, dir.join("notes copy.txt"));
    assert_eq!(
        fs::read(&copy).unwrap(),
        b"one\r\ntwo\r\n",
        "an unchanged file is copied byte for byte"
    );
    editor.active = 0;
    editor.go_to(1, |_| 3);
    editor.paste("!");
    let second = editor.duplicate().unwrap().unwrap();
    assert_eq!(second, dir.join("notes copy 2.txt"));
    assert_eq!(
        fs::read_to_string(&second).unwrap(),
        "one\r\ntwo!\r\n",
        "with the changes, in the file's line endings"
    );
    let doc = &editor.docs[editor.active];
    assert_eq!(
        (doc.path.as_ref(), doc.buf.cursor),
        (Some(&second), Pos { line: 1, col: 4 }),
        "the copy opens where the cursor was"
    );
    assert_eq!(editor.docs.len(), 3);
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "one\r\ntwo\r\n",
        "the original isn't saved"
    );
}

#[test]
fn duplicating_an_untitled_tab_or_a_view_makes_an_untitled_copy() {
    let mut editor = Editor::default();
    assert_eq!(editor.duplicate(), Ok(None), "no tab, no copy");
    editor.open_view("diff".into(), "+a\n-b");
    editor.go_to(1, |_| 1);
    assert_eq!(editor.duplicate(), Ok(None));
    let copy = &editor.docs[1];
    assert_eq!(
        (copy.path.as_ref(), copy.view.as_ref(), copy.buf.text()),
        (None, None, "+a\n-b".to_owned())
    );
    assert_eq!(copy.buf.cursor, Pos { line: 1, col: 1 });
    assert!(!editor.read_only(), "the copy can be edited");
}

#[test]
fn the_open_files_are_remembered_and_restored_with_their_cursors() {
    let dir = temp_dir("restore");
    let (a, b) = (
        file(&dir, "a.txt", "x\ny\nz"),
        file(&dir, "b.txt", "x\ny\nz"),
    );
    let mut editor = Editor::default();
    editor.open(&a).unwrap();
    editor.go_to(2, |_| 1);
    editor.open(&b).unwrap();
    editor.go_to(1, |_| 0);
    editor.new_untitled();
    editor.open_view("diff".into(), "+x");
    editor.active = 1;
    let (files, active) = editor.saved();
    assert_eq!(
        files,
        [
            (a.clone(), Pos { line: 2, col: 1 }),
            (b.clone(), Pos { line: 1, col: 0 })
        ],
        "only tabs of files"
    );
    assert_eq!(active, 1);

    let mut fresh = Editor::default();
    fresh.restore(&files, active);
    assert_eq!(fresh.docs.len(), 2);
    assert_eq!(
        (fresh.active, fresh.docs[0].buf.cursor),
        (1, Pos { line: 2, col: 1 })
    );
    fs::remove_file(&a).unwrap();
    let mut fresh = Editor::default();
    fresh.restore(&files, active);
    let doc = &fresh.docs[0];
    assert_eq!(
        (
            fresh.docs.len(),
            doc.path.as_ref(),
            doc.buf.cursor,
            fresh.active
        ),
        (1, Some(&b), Pos { line: 1, col: 0 }, 0),
        "a file that's gone is left out"
    );
}

#[test]
fn going_to_a_line_counts_from_one_and_stops_at_the_last_line() {
    let mut editor = Editor::default();
    editor.go_to_line(3);
    editor.go_to(3, |_| 0);
    assert!(editor.doc().is_none(), "nothing to move without a tab");
    editor.new_untitled();
    editor.paste("a\nbb\nccc");
    let cursor = |editor: &mut Editor| editor.doc().unwrap().buf.cursor;
    editor.go_to_line(2);
    assert_eq!(cursor(&mut editor), Pos { line: 1, col: 0 });
    editor.go_to_line(0);
    assert_eq!(
        cursor(&mut editor),
        Pos::default(),
        "line 0 is the first line"
    );
    editor.go_to(99, str::len);
    assert_eq!(cursor(&mut editor), Pos { line: 2, col: 3 });
    editor.go_to(0, |_| 99);
    assert_eq!(
        cursor(&mut editor),
        Pos { line: 0, col: 1 },
        "a column past the end is the end"
    );
}

#[test]
fn the_next_problem_wraps_around_and_counts_them() {
    let mut editor = Editor::default();
    assert_eq!(editor.next_problem(), "No file open.");
    let path = PathBuf::from("/project/main.rs");
    editor
        .docs
        .push(Doc::new(Some(path.clone()), "a\nb\nc\nd\ne", false));
    assert_eq!(editor.next_problem(), "No problems reported in this file.");
    let problem = |line, message: &str| Diagnostic {
        line,
        severity: 1,
        message: message.into(),
    };
    (editor.diagnostics).insert(path.clone(), vec![problem(1, "one"), problem(3, "three")]);
    let mut visits = Vec::new();
    for _ in 0..3 {
        let said = editor.next_problem();
        visits.push((said, editor.docs[0].buf.cursor.line));
    }
    let visit = |said: &str, line| (said.to_owned(), line);
    assert_eq!(
        visits,
        [
            visit("2 problems: one", 1),
            visit("2 problems: three", 3),
            visit("2 problems: one", 1)
        ],
        "past the last it starts over"
    );
    editor.diagnostics.insert(path, vec![problem(4, "only")]);
    assert_eq!(editor.next_problem(), "1 problem: only");
}

#[test]
fn an_edit_from_claude_replaces_a_range_in_its_tab_and_shows_that_tab() {
    let mut editor = Editor::default();
    editor.new_untitled();
    editor.paste("let x = 1;");
    editor.new_untitled();
    editor.apply_edit(0, Pos { line: 0, col: 4 }, Pos { line: 0, col: 5 }, "width");
    assert_eq!(editor.active, 0);
    let buf = &editor.docs[0].buf;
    assert_eq!(buf.text(), "let width = 1;");
    assert_eq!(buf.selected_text().as_deref(), Some("width"));
    editor.active = 1;
    editor.apply_edit(9, Pos::default(), Pos::default(), "x");
    assert_eq!(editor.active, 1, "no such tab, so nothing happens");
}

#[test]
fn pasting_turns_every_line_ending_into_a_newline_and_never_changes_a_view() {
    let mut editor = Editor::default();
    editor.paste("nowhere to go");
    assert!(editor.docs.is_empty());
    editor.new_untitled();
    editor.paste("a\r\nb\rc\nd");
    assert_eq!(editor.docs[0].buf.text(), "a\nb\nc\nd");
    editor.open_view("diff".into(), "+x");
    editor.paste("y");
    assert_eq!(editor.docs[1].buf.text(), "+x");
}

#[test]
fn a_view_can_be_moved_in_copied_and_searched_but_not_changed() {
    let mut editor = Editor::default();
    editor.open_view("git diff".into(), "+added\n-removed");
    assert!(editor.read_only());
    assert_eq!(editor.docs[0].language(), "Diff");
    for key in [
        plain(KeyCode::Char('x')),
        plain(KeyCode::Enter),
        plain(KeyCode::Backspace),
        ctrl('v'),
        ctrl('x'),
        ctrl('z'),
    ] {
        editor.on_key(key, "pasted");
    }
    assert!(
        matches!(editor.on_key(ctrl('s'), ""), EditorCmd::None),
        "nothing to save"
    );
    let doc = &editor.docs[0];
    assert_eq!(
        (doc.buf.text().as_str(), doc.buf.is_dirty()),
        ("+added\n-removed", false)
    );
    editor.on_key(plain(KeyCode::Down), "");
    assert_eq!(editor.docs[0].buf.cursor.line, 1);
    editor.on_key(ctrl('a'), "");
    match editor.on_key(ctrl('c'), "") {
        EditorCmd::Copied(text) => assert_eq!(text, "+added\n-removed"),
        _ => panic!("Ctrl+C copies in a view"),
    }
    assert!(matches!(editor.on_key(ctrl('f'), ""), EditorCmd::Find));
}

#[test]
fn a_second_view_takes_the_place_of_the_first() {
    let mut editor = Editor::default();
    editor.new_untitled();
    editor.open_view("one".into(), "1");
    editor.active = 0;
    editor.open_view("two".into(), "2");
    assert_eq!(editor.docs.len(), 2);
    let doc = &editor.docs[1];
    assert_eq!(
        (editor.active, doc.title(), doc.buf.text()),
        (1, "two".to_owned(), "2".to_owned())
    );
}

#[test]
fn an_untitled_tab_asks_where_to_save_and_saving_as_picks_the_language() {
    let dir = temp_dir("save-as");
    let mut editor = Editor::default();
    assert!(matches!(editor.save(), EditorCmd::None), "no tab");
    editor.new_untitled();
    editor.paste("fn main() {}");
    assert!(matches!(editor.save(), EditorCmd::SaveAs));
    let path = dir.join("main.rs");
    editor.docs[0].save_to(&path).unwrap();
    let doc = &editor.docs[0];
    assert_eq!(
        (doc.path.as_deref(), doc.language(), doc.buf.is_dirty()),
        (Some(path.as_path()), "Rust", false)
    );
    assert_eq!((doc.saves, doc.title()), (1, "main.rs".to_owned()));
    assert_eq!(fs::read_to_string(&path).unwrap(), "fn main() {}");
    // Saved as Markdown it gains a preview; under a picture's name it stays text.
    editor.docs[0].save_to(&dir.join("notes.md")).unwrap();
    assert!(editor.docs[0].switches());
    editor.docs[0].save_to(&dir.join("shot.png")).unwrap();
    assert!(!editor.docs[0].textless() && !editor.docs[0].switches());
    assert_eq!(
        fs::read_to_string(dir.join("shot.png")).unwrap(),
        "fn main() {}"
    );
    assert_eq!(editor.docs[0].saves, 3);
}

#[test]
fn a_failed_save_says_why_and_keeps_the_changes() {
    let dir = temp_dir("save-fails");
    let sub = dir.join("sub");
    fs::create_dir(&sub).unwrap();
    let path = file(&sub, "f.txt", "a");
    let mut editor = Editor::default();
    editor.open(&path).unwrap();
    editor.paste("b");
    fs::remove_dir_all(&sub).unwrap();
    match editor.save() {
        EditorCmd::Message(message) => {
            assert!(message.starts_with("Save failed: "), "{message}")
        }
        _ => panic!("the folder is gone, so the save fails"),
    }
    assert!(editor.docs[0].buf.is_dirty());
}

#[test]
fn ctrl_s_saves_and_ctrl_r_reloads_from_disk() {
    let dir = temp_dir("save-reload");
    let path = file(&dir, "f.txt", "one");
    let mut editor = Editor::default();
    editor.open(&path).unwrap();
    editor.paste("new ");
    assert!(editor.has_unsaved());
    assert!(matches!(editor.on_key(ctrl('s'), ""), EditorCmd::None));
    assert_eq!(fs::read_to_string(&path).unwrap(), "new one");
    assert!(!editor.has_unsaved());
    assert_eq!(editor.docs[0].saves, 1);

    editor.paste("x");
    fs::write(&path, "a\r\nb\r\n").unwrap();
    assert!(matches!(editor.on_key(ctrl('r'), ""), EditorCmd::None));
    let doc = &editor.docs[0];
    assert_eq!(
        (doc.buf.text(), doc.contents(), doc.buf.is_dirty()),
        ("a\nb\n".to_owned(), "a\r\nb\r\n".to_owned(), false),
        "reloaded, with its new line endings"
    );
    fs::remove_file(&path).unwrap();
    match editor.on_key(ctrl('r'), "") {
        EditorCmd::Message(message) => {
            assert!(message.starts_with("Reload failed: "), "{message}")
        }
        _ => panic!("a missing file can't be reloaded"),
    }
}

#[test]
fn a_file_deleted_and_made_again_asks_before_it_is_reloaded() {
    let dir = temp_dir("came-back");
    let path = file(&dir, "f.txt", "one");
    let mut editor = Editor::default();
    editor.open(&path).unwrap();
    assert!(!editor.check_disk(), "nothing changed");
    fs::remove_file(&path).unwrap();
    assert!(editor.check_disk());
    assert!(!editor.check_disk(), "told once");
    assert_eq!(
        screen(&mut editor, 70, 4)[1].trim_end(),
        " Deleted on disk. Ctrl+S saves it again."
    );
    fs::write(&path, "two!").unwrap();
    assert!(editor.check_disk());
    let doc = &editor.docs[0];
    assert_eq!(
        (doc.conflict, doc.buf.text().as_str()),
        (Some(Conflict::Changed), "one"),
        "kept until a reload is asked for"
    );
    assert_eq!(
        screen(&mut editor, 70, 4)[1].trim_end(),
        " Changed on disk. Ctrl+R reload  Ctrl+S overwrite (asks first)"
    );
    editor.on_key(ctrl('r'), "");
    let doc = &editor.docs[0];
    assert_eq!((doc.conflict, doc.buf.text().as_str()), (None, "two!"));
}

#[test]
fn a_clean_file_that_turns_binary_keeps_its_text_and_shows_a_conflict() {
    let dir = temp_dir("turned-binary");
    let path = file(&dir, "f.txt", "text");
    let mut editor = Editor::default();
    editor.open(&path).unwrap();
    fs::write(&path, b"bin\0ary").unwrap();
    assert!(editor.check_disk());
    let doc = &editor.docs[0];
    assert_eq!(
        (doc.conflict, doc.buf.text().as_str()),
        (Some(Conflict::Changed), "text")
    );
}

#[test]
fn renaming_an_open_file_or_its_folder_keeps_its_tab_on_it() {
    let dir = temp_dir("renamed");
    let old = dir.join("old");
    fs::create_dir(&old).unwrap();
    let inside = file(&old, "f.txt", "one");
    let other = file(&dir, "other.txt", "x");
    let mut editor = Editor::default();
    editor.open(&inside).unwrap();
    editor.open(&other).unwrap();
    let new = dir.join("new");
    fs::rename(&old, &new).unwrap();
    editor.path_renamed(&old, &new);
    assert_eq!(editor.docs[0].path, Some(new.join("f.txt")));
    assert_eq!(
        editor.docs[1].path,
        Some(other),
        "others stay where they are"
    );
    assert!(!editor.check_disk(), "the file's stamp moved with it");

    let renamed = new.join("g.txt");
    fs::rename(new.join("f.txt"), &renamed).unwrap();
    editor.path_renamed(&new.join("f.txt"), &renamed);
    assert_eq!(
        editor.docs[0].path.as_deref().map(Path::as_os_str),
        Some(renamed.as_os_str()),
        "exactly the new path"
    );
    editor.active = 0;
    editor.paste("two ");
    assert!(matches!(editor.save(), EditorCmd::None));
    assert_eq!(fs::read_to_string(&renamed).unwrap(), "two one");
}

#[test]
fn a_proposal_opens_in_a_tab_of_its_own_marked_against_the_file() {
    let dir = temp_dir("proposal");
    let path = file(&dir, "f.txt", "a\r\nb\r\n");
    let mut editor = Editor::default();
    editor.open(&path).unwrap();
    let proposal = |tab: &str| Proposal {
        client: 7,
        tab: tab.into(),
        call: serde_json::Value::Null,
    };
    editor.open_proposal(proposal("t1"), &path, "a\r\nb\r\n", "a\r\nB\r\n");
    assert_eq!(editor.active, 1);
    let doc = &editor.docs[1];
    assert_eq!(
        (doc.title(), doc.buf.text(), doc.contents()),
        (
            "f.txt (proposed)".to_owned(),
            "a\nB\n".to_owned(),
            "a\r\nB\r\n".to_owned()
        ),
        "saved back with the file's line endings"
    );
    assert_eq!(editor.hints(), Some(PROPOSAL_HINTS));
    assert!(matches!(editor.save(), EditorCmd::Accept));
    let cells = drawn(&mut editor, 30, 5);
    assert_eq!(
        (cells[(2, 2)].symbol(), cells[(3, 2)].symbol()),
        ("▎", "B"),
        "the changed line is marked"
    );
    assert_eq!(cells[(2, 2)].fg, Color::Yellow);
    assert_eq!(
        editor.known_bases(),
        [(path.clone(), None)],
        "only the file's own tab has a git base"
    );

    // The file changing on disk reloads its tab, never the proposal's.
    fs::write(&path, "a\r\nb\r\nc\r\n").unwrap();
    assert!(editor.check_disk());
    assert_eq!(editor.docs[1].buf.text(), "a\nB\n");
    editor.open(&path).unwrap();
    assert_eq!(editor.active, 0, "opening the file goes to its own tab");

    editor.open_proposal(proposal("t2"), &path, "", "x");
    let taken = editor.take_proposals(|proposal| proposal.tab == "t1");
    assert_eq!(taken.len(), 1);
    assert_eq!(taken[0].buf.text(), "a\nB\n");
    let titles: Vec<String> = editor.docs.iter().map(Doc::title).collect();
    assert_eq!(titles, ["f.txt", "f.txt (proposed)"]);
    assert_eq!(editor.active, 1, "kept on a tab that's still there");
}

#[test]
fn git_bases_mark_added_changed_and_removed_lines_in_the_gutter() {
    let dir = temp_dir("marks");
    let edited = file(&dir, "edited.txt", "a\nB\nc\nd\ne");
    let shorter = file(&dir, "shorter.txt", "a\nb");
    let mut editor = Editor::default();
    editor.open(&edited).unwrap();
    editor.open(&shorter).unwrap();
    assert_eq!(
        editor.known_bases(),
        [(edited.clone(), None), (shorter.clone(), None)]
    );
    let head = Some("abc123".to_owned());
    editor.apply_bases(
        &head,
        &[
            (edited.clone(), Some("a\nb\nc\nd".into())),
            (shorter.clone(), Some("a\nx\nb".into())),
        ],
    );
    assert_eq!(
        editor.known_bases(),
        [(edited, head.clone()), (shorter, head)]
    );
    let signs = |editor: &mut Editor, lines: u16| {
        let cells = drawn(editor, 20, lines + 1);
        (1..=lines)
            .map(|y| (cells[(2, y)].symbol().to_owned(), cells[(2, y)].fg))
            .collect::<Vec<_>>()
    };
    let none = (" ".to_owned(), Color::Reset);
    let sign = |s: &str, color| (s.to_owned(), color);
    assert_eq!(
        signs(&mut editor, 2),
        [none.clone(), sign("▁", Color::Red)],
        "a removed line is marked on the line after it"
    );
    editor.active = 0;
    assert_eq!(
        signs(&mut editor, 5),
        [
            none.clone(),
            sign("▎", Color::Yellow),
            none.clone(),
            none,
            sign("▎", Color::Green)
        ]
    );
}

#[test]
fn the_gutter_numbers_lines_and_the_view_follows_the_cursor() {
    let mut editor = Editor::default();
    editor.new_untitled();
    let lines: Vec<String> = (0..100).map(|i| format!("line {i}")).collect();
    editor.paste(&lines.join("\n"));
    editor.go_to(49, |_| 0);
    let rows = screen(&mut editor, 30, 11);
    assert_eq!(
        rows[1].trim_end(),
        "  41 line 40",
        "scrolled so the cursor shows"
    );
    assert_eq!(rows[10].trim_end(), "  50 line 49");
    assert_eq!(editor.cursor_at, Some(Rect::new(5, 10, 1, 1)));

    // A long line scrolls sideways to keep the cursor in view.
    let long: String = (0..200)
        .map(|i| char::from(b'a' + (i % 26) as u8))
        .collect();
    editor.new_untitled();
    editor.paste(&long);
    let rows = screen(&mut editor, 30, 3);
    assert_eq!(rows[1], " 1 stuvwxyzabcdefghijklmnopqr ");
    assert_eq!(editor.cursor_at, Some(Rect::new(29, 1, 1, 1)));
}

#[test]
fn problems_show_after_their_line_in_their_color() {
    let mut editor = Editor::default();
    let path = PathBuf::from("/project/lib.rs");
    editor
        .docs
        .push(Doc::new(Some(path.clone()), "a\nb\nc\nd", false));
    let problem = |line, severity, message: &str| Diagnostic {
        line,
        severity,
        message: message.into(),
    };
    editor.diagnostics.insert(
        path,
        vec![
            problem(0, 1, "bad"),
            problem(1, 2, "odd"),
            problem(2, 4, "hint"),
        ],
    );
    let cells = drawn(&mut editor, 30, 5);
    let row = |y: u16| (0..30).map(|x| cells[(x, y)].symbol()).collect::<String>();
    assert_eq!(row(1).trim_end(), " 1 a   bad");
    for (y, color) in [(1, Color::Red), (2, Color::Yellow), (3, Color::Blue)] {
        assert_eq!(cells[(1, y)].fg, color, "the line number, on row {y}");
        assert_eq!(cells[(7, y)].fg, color, "the message, on row {y}");
        assert!(cells[(7, y)].modifier.contains(Modifier::ITALIC));
    }
    assert_eq!(row(4).trim_end(), " 4 d", "a line with no problem");
}

#[test]
fn an_empty_editor_says_how_to_open_a_file() {
    let mut editor = Editor::default();
    let rows = screen(&mut editor, 60, 2);
    assert_eq!(
        rows[0].trim_end(),
        "Ctrl+P finds a file by name. Alt+T starts a new one."
    );
    assert_eq!(
        (editor.hints(), editor.read_only(), editor.shows_picture()),
        (None, false, false)
    );
    assert!(matches!(
        editor.on_key(plain(KeyCode::Char('x')), ""),
        EditorCmd::None
    ));
    assert!(matches!(editor.on_key(ctrl('s'), ""), EditorCmd::None));
    assert!(!editor.has_unsaved());
}

#[test]
fn a_suggestion_of_several_lines_draws_the_rest_under_the_cursor_line() {
    let mut editor = Editor::default();
    editor.new_untitled();
    editor.paste("fn main() {\nnext\nlast");
    editor.go_to(0, str::len);
    let doc = &editor.docs[0];
    let rest: Vec<String> = (1..=9).map(|i| i.to_string()).collect();
    editor.ghost = Some(Ghost {
        doc: 0,
        revision: doc.buf.revision(),
        at: doc.buf.cursor,
        text: format!("x\n{}", rest.join("\n")),
    });
    let cells = drawn(&mut editor, 30, 12);
    let rows: Vec<String> = (0..12)
        .map(|y| (0..30).map(|x| cells[(x, y)].symbol()).collect::<String>())
        .map(|row| row.trim_end().to_owned())
        .collect();
    assert_eq!(
        rows[1..11],
        [
            " 1 fn main() {x",
            "   1",
            "   2",
            "   3",
            "   4",
            "   5",
            "   6",
            "   7",
            " 2 next",
            " 3 last"
        ],
        "no more than seven rows under it"
    );
    assert_eq!(editor.ghost_rows, Some((0, 7)));
    assert_eq!(cells[(14, 1)].fg, theme::MUTED, "the suggestion is dim");
    assert!(cells[(14, 1)].modifier.contains(Modifier::ITALIC));

    // A click on its rows is a click on the cursor's line; below them, on the file's lines.
    editor.on_mouse(left_click(4, 10));
    assert_eq!(editor.docs[0].buf.cursor, Pos { line: 2, col: 1 });
    editor.on_mouse(left_click(5, 4));
    assert_eq!(editor.docs[0].buf.cursor, Pos { line: 0, col: 2 });
}

#[test]
fn clicking_and_dragging_in_the_text_moves_the_cursor_and_selects() {
    let mut editor = Editor::default();
    editor.new_untitled();
    editor.paste("alpha\nbeta\ngamma");
    screen(&mut editor, 30, 6);
    let gutter = editor.gutter;
    assert_eq!(gutter, 3);
    let cursor = |editor: &Editor| editor.docs[0].buf.cursor;
    editor.on_mouse(left_click(gutter + 2, 1));
    assert_eq!(cursor(&editor), Pos { line: 0, col: 2 });
    let drag = MouseEventKind::Drag(MouseButton::Left);
    editor.on_mouse(mouse(drag, gutter + 3, 3));
    let selected = |editor: &Editor| editor.docs[0].buf.selected_text();
    assert_eq!(selected(&editor).as_deref(), Some("pha\nbeta\ngam"));
    editor.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), gutter + 3, 3));
    editor.on_mouse(mouse(drag, gutter, 1));
    assert_eq!(
        selected(&editor).as_deref(),
        Some("pha\nbeta\ngam"),
        "with the button up, a drag selects nothing more"
    );
    editor.on_mouse(left_click(29, 2));
    assert_eq!(
        cursor(&editor),
        Pos { line: 1, col: 4 },
        "past the end of a line is its end"
    );
    editor.on_mouse(left_click(gutter + 1, 5));
    assert_eq!(
        cursor(&editor),
        Pos { line: 2, col: 1 },
        "below the text is its last line"
    );
    editor.on_mouse(left_click(0, 1));
    assert_eq!(
        cursor(&editor),
        Pos::default(),
        "the gutter is the start of the line"
    );
}

#[test]
fn the_wheel_scrolls_the_text_and_a_key_brings_the_cursor_back_into_view() {
    let mut editor = Editor::default();
    editor.new_untitled();
    let lines: Vec<String> = (0..50).map(|i| format!("l{i}")).collect();
    editor.paste(&lines.join("\n"));
    editor.go_to(0, |_| 0);
    let first_row = |editor: &mut Editor| screen(editor, 20, 6)[1].trim_end().to_owned();
    assert_eq!(first_row(&mut editor), "  1 l0");
    editor.on_mouse(mouse(MouseEventKind::ScrollDown, 5, 3));
    assert_eq!(first_row(&mut editor), "  4 l3");
    assert_eq!(
        editor.docs[0].buf.cursor,
        Pos::default(),
        "the cursor stays"
    );
    for _ in 0..5 {
        editor.on_mouse(mouse(MouseEventKind::ScrollUp, 5, 3));
    }
    assert_eq!(first_row(&mut editor), "  1 l0", "no further than the top");
    for _ in 0..20 {
        editor.on_mouse(mouse(MouseEventKind::ScrollDown, 5, 3));
    }
    assert_eq!(
        first_row(&mut editor),
        " 50 l49",
        "no further than the last line"
    );
    editor.on_key(plain(KeyCode::Right), "");
    assert_eq!(first_row(&mut editor), "  1 l0");
}

#[test]
fn clicking_a_tab_shows_it_a_double_click_asks_to_rename_and_a_drag_moves_it() {
    let dir = temp_dir("tab-clicks");
    let paths: Vec<PathBuf> = ["a", "b", "c"]
        .iter()
        .map(|name| file(&dir, &format!("{name}.txt"), name))
        .collect();
    let mut editor = Editor::default();
    for path in &paths {
        editor.open(path).unwrap();
    }
    screen(&mut editor, 60, 4);
    let at = |editor: &Editor, tab| {
        let rect = editor.tabs.rect(tab).unwrap();
        (rect.x, rect.y)
    };
    let (x, y) = at(&editor, 0);
    let (last_x, last_y) = at(&editor, 2);
    assert_eq!(editor.tab_at(x, y), Some(0));
    assert_eq!(editor.on_mouse(left_click(x, y)), None);
    assert_eq!(editor.active, 0);
    assert_eq!(
        editor.on_mouse(left_click(x, y)),
        Some(paths[0].clone()),
        "a double click names the file to rename"
    );
    assert_eq!(
        editor.on_mouse(left_click(x, y)),
        None,
        "a third click starts over"
    );
    let drag = MouseEventKind::Drag(MouseButton::Left);
    assert_eq!(editor.on_mouse(mouse(drag, last_x, last_y)), None);
    editor.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), last_x, last_y));
    let titles: Vec<String> = editor.docs.iter().map(Doc::title).collect();
    assert_eq!(titles, ["b.txt", "c.txt", "a.txt"]);
    assert_eq!(editor.active, 2);
    assert!(
        editor.docs.iter().all(|doc| doc.buf.selection().is_none()),
        "dragging a tab selects no text"
    );
}

#[test]
fn a_markdown_preview_scrolls_by_keys_and_wheel_and_stops_at_its_ends() {
    let dir = temp_dir("preview-scroll");
    let paragraphs: Vec<String> = (0..40).map(|i| format!("Para {i}")).collect();
    let path = file(&dir, "long.md", &paragraphs.join("\n\n"));
    let mut editor = Editor::default();
    editor.open(&path).unwrap();
    // Paragraphs and the blank lines between them: line 2n is "Para n".
    let rows = |editor: &mut Editor| screen(editor, 30, 11);
    assert_eq!(rows(&mut editor)[1].trim_end(), " Para 0");
    let after = |editor: &mut Editor, key| {
        editor.on_key(plain(key), "");
        let rows = rows(editor);
        (rows[1].trim_end().to_owned(), rows[2].trim_end().to_owned())
    };
    let shows = |first: &str, second: &str| (first.to_owned(), second.to_owned());
    assert_eq!(
        after(&mut editor, KeyCode::Up),
        shows(" Para 0", ""),
        "no higher than the top"
    );
    assert_eq!(after(&mut editor, KeyCode::Down), shows("", " Para 1"));
    assert_eq!(
        after(&mut editor, KeyCode::PageDown),
        shows("", " Para 6"),
        "a page is ten rows"
    );
    assert_eq!(after(&mut editor, KeyCode::End), shows("", " Para 35"));
    assert_eq!(
        rows(&mut editor)[10].trim_end(),
        " Para 39",
        "the end shows the last line at the bottom"
    );
    assert_eq!(after(&mut editor, KeyCode::PageUp), shows("", " Para 30"));
    assert_eq!(after(&mut editor, KeyCode::Home), shows(" Para 0", ""));
    editor.on_mouse(mouse(MouseEventKind::ScrollDown, 5, 5));
    assert_eq!(
        rows(&mut editor)[2].trim_end(),
        " Para 2",
        "the wheel scrolls three rows"
    );
    editor.on_mouse(mouse(MouseEventKind::ScrollUp, 5, 5));
    assert_eq!(rows(&mut editor)[1].trim_end(), " Para 0");
}

#[test]
fn edits_made_in_code_show_in_the_preview_and_can_be_saved_from_it() {
    let dir = temp_dir("preview-edit");
    let path = file(&dir, "README.md", "# Old\n");
    let mut editor = Editor::default();
    editor.open(&path).unwrap();
    assert_eq!(screen(&mut editor, 40, 6)[1].trim_end(), " Old");
    assert!(
        matches!(editor.on_key(ctrl('f'), ""), EditorCmd::None),
        "a preview has no text to find in"
    );
    assert!(matches!(editor.on_key(ctrl('k'), ""), EditorCmd::Ask));
    editor.toggle_look();
    assert_eq!(editor.hints(), None, "the text has no hints of its own");
    editor.on_key(ctrl('a'), "");
    for c in "# New".chars() {
        editor.on_key(plain(KeyCode::Char(c)), "");
    }
    editor.toggle_look();
    assert_eq!(screen(&mut editor, 40, 6)[1].trim_end(), " New");
    assert!(matches!(editor.on_key(ctrl('s'), ""), EditorCmd::None));
    assert_eq!(fs::read_to_string(&path).unwrap(), "# New");
    assert!(!editor.has_unsaved());

    // A file with nothing to preview has no switch.
    editor.new_untitled();
    editor.toggle_look();
    assert_eq!(editor.docs[1].look, Look::Code);
}

#[test]
fn an_svg_opens_as_a_picture_with_a_switch_to_its_text() {
    let dir = temp_dir("svg");
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10" fill="red"/></svg>"#;
    let path = file(&dir, "logo.svg", svg);
    let mut editor = Editor::default();
    editor.open(&path).unwrap();
    let doc = &editor.docs[0];
    assert!(doc.previewing() && doc.switches() && !doc.textless());
    assert!(editor.shows_picture() && !editor.read_only());
    assert_eq!(editor.hints(), Some(PREVIEW_HINTS));
    let rows = screen(&mut editor, 50, 10);
    assert!(rows[0].ends_with(" Preview  Code "), "{:?}", rows[0]);
    assert_eq!(rows[9].trim(), "20 × 10 · SVG");
    editor.on_key(with(KeyCode::Char('v'), KeyModifiers::ALT), "");
    assert!(!editor.shows_picture());
    assert!(screen(&mut editor, 50, 10)[1].contains("<svg"));
}

#[test]
fn a_broken_svg_says_why_it_cant_be_drawn() {
    let dir = temp_dir("broken-svg");
    let path = file(&dir, "bad.svg", "<svg");
    let mut editor = Editor::default();
    editor.open(&path).unwrap();
    let rows = screen(&mut editor, 120, 6);
    assert!(rows[1].trim().starts_with("Can't draw this: "), "{rows:#?}");
}

#[test]
fn a_picture_that_cannot_be_decoded_does_not_open() {
    let dir = temp_dir("broken-png");
    let path = file(&dir, "bad.png", "not a picture");
    let mut editor = Editor::default();
    assert!(editor.open(&path).is_err());
    assert!(editor.docs.is_empty());
}

#[test]
fn a_picture_changed_on_disk_is_shown_anew() {
    let dir = temp_dir("image-changed");
    let path = dir.join("dot.png");
    image::RgbaImage::new(4, 2).save(&path).unwrap();
    let mut editor = Editor::default();
    editor.open(&path).unwrap();
    let before = fs::metadata(&path).unwrap().len();
    let gradient = |x, y| image::Rgba([x as u8 * 8, y as u8 * 12, 0, 255]);
    image::RgbaImage::from_fn(30, 20, gradient)
        .save(&path)
        .unwrap();
    let after = fs::metadata(&path).unwrap().len();
    assert_ne!(before, after, "so the change shows in the size too");
    assert!(editor.check_disk());
    assert_eq!(
        picture_caption(&editor.docs[0]),
        format!("30 × 20 · PNG · {after} B")
    );
}

#[test]
fn ctrl_k_asks_about_text_but_not_about_a_picture() {
    let dir = temp_dir("ask");
    let mut editor = Editor::default();
    editor.new_untitled();
    assert!(matches!(editor.on_key(ctrl('k'), ""), EditorCmd::Ask));
    editor.open_view("diff".into(), "+x");
    assert!(
        matches!(editor.on_key(ctrl('k'), ""), EditorCmd::Ask),
        "a diff is worth asking about"
    );
    let png = dir.join("dot.png");
    image::RgbaImage::new(2, 2).save(&png).unwrap();
    editor.open(&png).unwrap();
    assert!(matches!(editor.on_key(ctrl('k'), ""), EditorCmd::None));
}

#[test]
fn shortcut_keys_tell_the_app_what_to_do() {
    let mut editor = Editor::default();
    editor.new_untitled();
    editor.paste("abc");
    let shift = KeyModifiers::SHIFT;
    assert!(matches!(editor.on_key(ctrl('f'), ""), EditorCmd::Find));
    assert!(matches!(editor.on_key(ctrl('g'), ""), EditorCmd::GoToLine));
    assert!(matches!(
        editor.on_key(plain(KeyCode::F(12)), ""),
        EditorCmd::Definition
    ));
    assert!(matches!(
        editor.on_key(plain(KeyCode::F(8)), ""),
        EditorCmd::NextProblem
    ));
    match editor.on_key(with(KeyCode::F(12), shift), "") {
        EditorCmd::Message(message) => assert_eq!(message, "Nowhere to go back to."),
        _ => panic!("Shift+F12 with nowhere to go back to"),
    }
    assert!(
        matches!(editor.on_key(plain(KeyCode::F(3)), ""), EditorCmd::Find),
        "F3 with nothing to find asks what to find"
    );
    editor.find_query = "zz".into();
    match editor.on_key(plain(KeyCode::F(3)), "") {
        EditorCmd::Message(message) => assert_eq!(message, "Not found: zz"),
        _ => panic!("zz isn't there"),
    }
    editor.find_query = "b".into();
    assert!(matches!(
        editor.on_key(plain(KeyCode::F(3)), ""),
        EditorCmd::None
    ));
    assert_eq!(editor.docs[0].buf.selected_text().as_deref(), Some("b"));
    assert!(matches!(
        editor.on_key(with(KeyCode::F(3), shift), ""),
        EditorCmd::None
    ));
    assert_eq!(
        editor.docs[0].buf.selection(),
        Some((Pos { line: 0, col: 1 }, Pos { line: 0, col: 2 })),
        "Shift+F3 finds backwards, round to the same one"
    );
}
