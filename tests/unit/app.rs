//! Unit tests for `src/app.rs`. Compiled as its `tests` module through the `#[path]` there, so
//! they reach private items.

use super::*;
use crate::ui::modal::fuzzy_score;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use std::sync::mpsc;

#[test]
fn mentions_name_the_selected_lines() {
    let pos = |line, col| editor::Pos { line, col };
    assert_eq!(mention("src/a.rs", None), "@src/a.rs");
    assert_eq!(mention("a.rs", Some((pos(4, 2), pos(4, 7)))), "@a.rs#L5");
    assert_eq!(mention("a.rs", Some((pos(4, 0), pos(9, 3)))), "@a.rs#L5-10");
    assert_eq!(
        mention("a.rs", Some((pos(4, 0), pos(6, 0)))),
        "@a.rs#L5-6",
        "whole lines selected with Shift+Down end at the start of the next"
    );
}

#[test]
fn claude_proposes_a_change_and_the_user_accepts_or_rejects_it() {
    use std::time::Duration;
    let (mut app, dir) = app_in("proposal");
    let file = dir.join("a.txt");
    fs::write(&file, "old\n").unwrap();
    let (tx, rx) = mpsc::sync_channel(64);
    app.ide = Some(Ide::start(&dir, &dir.join("locks"), tx).unwrap());
    let mut claude = ide::tests::client(&dir.join("locks"));
    let propose = |app: &mut App, claude: &mut std::net::TcpStream, id: u64| {
        let input = json!({
            "old_file_path": file,
            "new_file_path": file,
            "new_file_contents": "new\n",
            "tab_name": "edit a.txt",
        });
        let params = json!({"name": "openDiff", "arguments": input});
        let call = json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": params});
        ide::tests::send(claude, call);
        app.handle(rx.recv_timeout(Duration::from_secs(5)).unwrap());
        assert_eq!(app.editor.doc().unwrap().title(), "a.txt (proposed)");
    };
    app.focus = Focus::Editor;

    propose(&mut app, &mut claude, 1);
    press(&mut app, KeyCode::Char('s'), KeyModifiers::CONTROL);
    let reply = ide::tests::receive(&mut claude);
    assert_eq!(reply["id"], 1);
    assert_eq!(reply["result"]["content"][0]["text"], "FILE_SAVED");
    assert_eq!(reply["result"]["content"][1]["text"], "new\n");
    assert!(app.editor.docs.is_empty(), "the proposal's tab closes");
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "old\n",
        "Claude writes it"
    );

    propose(&mut app, &mut claude, 2);
    app.handle(alt(KeyCode::Char('w')));
    let reply = ide::tests::receive(&mut claude);
    assert_eq!(reply["id"], 2);
    assert_eq!(reply["result"]["content"][0]["text"], "DIFF_REJECTED");
    assert!(app.editor.docs.is_empty());

    // Claude names the file, and reading a pipe would block forever.
    let pipe = dir.join("pipe");
    let made = std::process::Command::new("mkfifo").arg(&pipe).status();
    assert!(made.unwrap().success());
    let input = json!({"old_file_path": pipe, "new_file_path": pipe, "new_file_contents": "x\n"});
    app.open_diff(1, json!({}), &input);
    assert_eq!(app.editor.doc().unwrap().title(), "pipe (proposed)");
}

#[test]
fn alt_arrows_walk_tabs_across_panes() {
    use Focus::*;
    // Files' 3 tabs, 2 open files, 2 terminal tabs.
    let tabs = [3, 2, 2];
    assert_eq!(walk(tabs, Files, 0, 1), (Files, 1));
    assert_eq!(
        walk(tabs, Files, 2, 1),
        (Editor, 0),
        "past History into the editor"
    );
    assert_eq!(walk(tabs, Editor, 1, 1), (Claude, 0));
    assert_eq!(
        walk(tabs, Claude, 0, -1),
        (Editor, 1),
        "the editor's last tab"
    );
    assert_eq!(
        walk(tabs, Claude, 1, 1),
        (Files, 0),
        "round to the Files tab"
    );
    assert_eq!(walk(tabs, Files, 0, -1), (Claude, 1));
    // A pane with no tabs is one stop.
    assert_eq!(walk([3, 0, 0], Files, 2, 1), (Editor, 0));
    assert_eq!(walk([3, 0, 0], Editor, 0, 1), (Claude, 0));
    assert_eq!(walk([3, 0, 0], Claude, 0, 1), (Files, 0));
}

#[test]
fn ctrl_alt_arrows_jump_between_panes_and_leave_their_tabs() {
    let (mut app, dir) = app_in("jump");
    for name in ["a", "b"] {
        std::fs::write(dir.join(name), "").unwrap();
        app.open_file(&dir.join(name));
    }
    app.editor.active = 0;
    app.set_focus(Focus::Files);
    app.set_left(HISTORY);
    let mut jump = |code| {
        press(&mut app, code, KeyModifiers::CONTROL | KeyModifiers::ALT);
        (app.focus, app.left, app.editor.active)
    };
    assert_eq!(jump(KeyCode::Right), (Focus::Editor, HISTORY, 0));
    assert_eq!(jump(KeyCode::Right), (Focus::Claude, HISTORY, 0));
    assert_eq!(jump(KeyCode::Right), (Focus::Files, HISTORY, 0), "round");
    assert_eq!(jump(KeyCode::Left), (Focus::Claude, HISTORY, 0));
    assert_eq!(jump(KeyCode::Left), (Focus::Editor, HISTORY, 0));
}

fn test_app() -> App {
    let (tx, _rx) = mpsc::sync_channel(8);
    App::new(PathBuf::from("."), tx)
}

fn app_in(name: &str) -> (App, PathBuf) {
    let (app, dir, _events) = app_with_events(name);
    (app, dir)
}

/// An app in a fresh folder, with the events its background work sends.
fn app_with_events(name: &str) -> (App, PathBuf, mpsc::Receiver<Event>) {
    let dir = crate::test_support::dir(&format!("app-{name}"));
    let (tx, rx) = mpsc::sync_channel(8);
    (App::new(dir.clone(), tx), dir, rx)
}

/// Handles the app's events until a copy in the Files tab finishes.
fn wait_for_copy(app: &mut App, events: &mpsc::Receiver<Event>) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while let Ok(event) = events.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        let copied = matches!(event, Event::Copied { .. });
        app.handle(event);
        if copied {
            return;
        }
    }
    panic!("the copy didn't finish");
}

fn press(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    app.handle(Event::Input(TermEvent::Key(KeyEvent::new(code, modifiers))));
}

fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, KeyCode::Char(c), KeyModifiers::NONE);
    }
}

#[test]
fn new_file_prompt_creates_and_opens_it_then_save_writes_to_disk() {
    let (mut app, dir) = app_in("newfile");
    type_text(&mut app, "n");
    type_text(&mut app, "sub/hello.txt");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app.focus, Focus::Editor);
    assert!(dir.join("sub/hello.txt").is_file());
    type_text(&mut app, "hi");
    press(&mut app, KeyCode::Char('s'), KeyModifiers::CONTROL);
    assert_eq!(fs::read_to_string(dir.join("sub/hello.txt")).unwrap(), "hi");
}

#[test]
fn new_file_and_rename_refuse_to_overwrite_or_escape() {
    let (mut app, dir) = app_in("refuse");
    fs::write(dir.join("a.txt"), "A").unwrap();
    fs::write(dir.join("b.txt"), "B").unwrap();
    app.files.refresh();

    type_text(&mut app, "n");
    type_text(&mut app, "a.txt");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(app.message.is_some());
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "A");

    type_text(&mut app, "r");
    type_text(&mut app, "b.txt");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(app.message.as_deref().unwrap().contains("already exists"));
    assert_eq!(fs::read_to_string(dir.join("b.txt")).unwrap(), "B");

    type_text(&mut app, "n");
    type_text(&mut app, "../escaped.txt");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(!dir.parent().unwrap().join("escaped.txt").exists());
}

#[test]
fn rename_moves_the_open_buffer_and_delete_needs_confirmation() {
    let (mut app, dir) = app_in("rename");
    fs::write(dir.join("old.txt"), "text").unwrap();
    app.files.refresh();
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    app.set_focus(Focus::Files);

    type_text(&mut app, "r");
    type_text(&mut app, "new.txt");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(dir.join("new.txt").is_file() && !dir.join("old.txt").exists());
    assert_eq!(
        app.editor.docs[0].path.as_deref(),
        Some(dir.join("new.txt").as_path())
    );

    type_text(&mut app, "d");
    assert!(
        matches!(&app.modal, Some(Modal::Confirm { title, .. }) if title == "Move new.txt to the Trash?")
    );
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert!(
        dir.join("new.txt").is_file(),
        "Enter and Esc must not confirm a delete"
    );
    type_text(&mut app, "dy");
    assert!(!dir.join("new.txt").exists());
}

#[test]
fn quit_and_close_ask_only_when_there_are_unsaved_changes() {
    let (mut app, _) = app_in("quit");
    app.set_focus(Focus::Editor);
    press(&mut app, KeyCode::Char('t'), KeyModifiers::ALT);
    press(&mut app, KeyCode::Char('w'), KeyModifiers::ALT);
    assert!(
        app.modal.is_none() && app.editor.docs.is_empty(),
        "clean tab closes straight away"
    );

    press(&mut app, KeyCode::Char('t'), KeyModifiers::ALT);
    type_text(&mut app, "x");
    press(&mut app, KeyCode::Char('w'), KeyModifiers::ALT);
    assert!(app.modal.is_some());
    type_text(&mut app, "n");
    assert_eq!(app.editor.docs.len(), 1, "n keeps the tab");

    press(&mut app, KeyCode::Char('q'), KeyModifiers::CONTROL);
    assert!(!app.should_quit && app.modal.is_some());
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert!(!app.should_quit);
    press(&mut app, KeyCode::Char('q'), KeyModifiers::CONTROL);
    type_text(&mut app, "y");
    assert!(app.should_quit);
}

#[test]
fn updates_are_offered_when_idle_with_nothing_unsaved_and_reopen_once_installed() {
    let (mut app, _) = app_in("update");
    let idle = |app: &mut App| (0..OFFER_UPDATE_WHEN_IDLE).for_each(|_| app.handle(Event::Tick));
    app.handle(Event::Update("v9.0.0".into()));
    app.set_focus(Focus::Editor);
    press(&mut app, KeyCode::Char('t'), KeyModifiers::ALT);
    type_text(&mut app, "x");
    idle(&mut app);
    assert!(app.modal.is_none(), "a restart would lose the unsaved tab");

    app.editor.docs.clear();
    press(&mut app, KeyCode::Char('1'), KeyModifiers::ALT);
    app.handle(Event::Tick);
    assert!(app.modal.is_none(), "typing just now restarted the wait");
    idle(&mut app);
    let Some(Modal::Confirm { title, .. }) = &app.modal else {
        panic!("no offer");
    };
    assert!(title.contains("v9.0.0"));
    type_text(&mut app, "n");
    idle(&mut app);
    assert!(
        app.modal.is_none(),
        "asked again on the next hourly check, not before"
    );

    app.modal = Some(Modal::Wait("Updating".into()));
    app.handle(Event::Installed(Err("no network".into())));
    assert!(app.modal.is_none() && !app.should_quit);
    assert!(app.message.as_deref().unwrap().contains("no network"));

    app.modal = Some(Modal::Wait("Updating".into()));
    press(&mut app, KeyCode::Char('q'), KeyModifiers::CONTROL);
    assert!(!app.should_quit, "keys wait for the installer");
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    app.handle(Event::Installed(Ok(())));
    assert!(!app.should_quit, "Esc chose to keep working");

    app.modal = Some(Modal::Wait("Updating".into()));
    app.handle(Event::Installed(Ok(())));
    assert!(
        app.should_quit && app.reopen == Some(false),
        "no Claude to continue"
    );
}

#[test]
fn an_update_in_the_kalipso_window_closes_all_its_tabs_to_reopen_them() {
    let (mut app, _) = app_in("harbor");
    app.in_window = true;
    app.window_pane = Some(7);
    let record = session::window_file(&app.servers.config_path);
    let tabs = json!([
        {"pane": 3, "root": "/x/tides", "unsaved": true},
        {"pane": 7, "root": "/x/harbor"},
        {"pane": 9, "cwd": "/x"},
    ]);
    fs::write(&record, json!([{"active": 0, "tabs": tabs}]).to_string()).unwrap();
    app.handle(Event::Update("v9.0.0".into()));
    (0..OFFER_UPDATE_WHEN_IDLE).for_each(|_| app.handle(Event::Tick));
    let Some(Modal::Confirm { title, .. }) = &app.modal else {
        panic!("no offer");
    };
    assert_eq!(
        title,
        "Kalipso v9.0.0 is out. All 3 tabs will close and reopen. \
         Unsaved files in tides will be lost. Update and reopen?"
    );

    app.to_terminal.clear();
    app.modal = Some(Modal::Wait("Updating".into()));
    app.handle(Event::Installed(Ok(())));
    assert!(!app.should_quit, "the window closes it with the rest");
    assert_eq!(app.to_terminal, theme::user_var("KALIPSO_DO", "quit 1"));
}

#[test]
fn ctrl_q_asks_while_claude_is_open_and_alt_w_closes_it() {
    let mut app = test_app();
    app.claude.new_tab(Kind::Claude, None).unwrap();
    app.set_focus(Focus::Claude);
    press(&mut app, KeyCode::Char('q'), KeyModifiers::CONTROL);
    assert!(
        !app.should_quit && app.modal.is_some(),
        "Claude may be mid-task"
    );
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert!(!app.should_quit && app.modal.is_none());

    app.handle(alt(KeyCode::Char('w')));
    assert!(app.claude.tabs.is_empty());
    press(&mut app, KeyCode::Char('q'), KeyModifiers::CONTROL);
    assert!(app.should_quit, "nothing is left to stop");
}

/// Where `text` starts on a 140×40 screen, as `screen_text` draws it.
/// Where `text` is on the footer, the last row of a 140 × 40 screen.
fn in_footer(app: &mut App, text: &str) -> (u16, u16) {
    let mut terminal = Terminal::new(TestBackend::new(140, 40)).unwrap();
    terminal.draw(|frame| app.draw(frame)).unwrap();
    let line = row_text(terminal.backend().buffer(), 39);
    let col = line
        .find(text)
        .unwrap_or_else(|| panic!("no {text:?} in {line}"));
    (line[..col].chars().count() as u16, 39)
}

fn find_on_screen(app: &mut App, text: &str) -> (u16, u16) {
    let mut terminal = Terminal::new(TestBackend::new(140, 40)).unwrap();
    terminal.draw(|frame| app.draw(frame)).unwrap();
    let buffer = terminal.backend().buffer();
    for row in 0..40 {
        let line: String = (0..140).map(|col| buffer[(col, row)].symbol()).collect();
        if let Some(col) = line.find(text) {
            return (line[..col].chars().count() as u16, row);
        }
    }
    let all: Vec<String> = (0..40)
        .map(|row| (0..140).map(|col| buffer[(col, row)].symbol()).collect())
        .collect();
    panic!("{text} isn't on the screen:\n{}", all.join("\n"));
}

/// A press and a release, as a terminal sends a click.
fn click(app: &mut App, at: (u16, u16)) {
    mouse(app, MouseEventKind::Down(MouseButton::Left), at);
    mouse(app, MouseEventKind::Up(MouseButton::Left), at);
}

fn mouse(app: &mut App, kind: MouseEventKind, (column, row): (u16, u16)) {
    app.handle(Event::Input(TermEvent::Mouse(MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    })));
}

#[test]
fn terminal_tabs_are_numbered_by_place_as_they_open_and_close() {
    let mut app = test_app();
    screen_text(&mut app); // The first draw starts tab 1.
    app.claude.new_tab(Kind::Shell, None).unwrap();
    app.claude.new_tab(Kind::Shell, None).unwrap();
    app.set_focus(Focus::Claude);
    assert!(screen_text(&mut app).contains("3 terminal"));
    app.claude.active = 1;
    app.claude.close_tab();
    let screen = screen_text(&mut app);
    assert!(
        screen.contains("2 terminal") && !screen.contains("3 terminal"),
        "the tab after the closed one takes its number"
    );
    app.claude.new_tab(Kind::Shell, None).unwrap();
    let screen = screen_text(&mut app);
    assert!(
        screen.contains("3 terminal") && !screen.contains("4 terminal"),
        "a new tab takes the next place, not the next number ever used"
    );
}

#[test]
fn alt_t_opens_a_tab_that_asks_what_to_run_in_it_and_shift_arrows_switch_tabs() {
    use crate::panes::term::Tab;
    let mut app = test_app();
    screen_text(&mut app);
    assert_eq!(app.claude.tabs.len(), 1, "the pane starts with Claude");
    app.set_focus(Focus::Claude);
    press(&mut app, KeyCode::Char('t'), KeyModifiers::ALT);
    assert!(app.modal.is_none(), "the new tab asks, not a popup");
    assert_eq!((app.claude.tabs.len(), app.claude.active), (2, 1));
    let screen = screen_text(&mut app);
    for text in [
        "2 new",
        "What should this tab run?",
        "1 Terminal",
        "3 Codex",
        "4 Antigravity CLI",
        "a Amp",
        "d Droid",
    ] {
        assert!(screen.contains(text), "{text}");
    }
    assert!(
        app.notice()
            .unwrap()
            .to_string()
            .contains("Enter, 1-9 or a-d")
    );
    press(&mut app, KeyCode::Char('1'), KeyModifiers::NONE);
    assert!(
        matches!(app.claude.tabs[1], Tab::Run(_)),
        "a digit starts it in that tab"
    );
    assert_eq!((app.claude.tabs.len(), app.claude.active), (2, 1));

    press(&mut app, KeyCode::Char('t'), KeyModifiers::ALT);
    press(&mut app, KeyCode::Down, KeyModifiers::NONE);
    press(&mut app, KeyCode::Down, KeyModifiers::NONE);
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!((app.claude.tabs.len(), app.claude.active), (3, 2));
    let screen = screen_text(&mut app);
    for title in ["1 claude", "2 terminal", "3 codex"] {
        assert!(screen.contains(title), "{title}");
    }

    press(&mut app, KeyCode::Char('t'), KeyModifiers::ALT);
    let terminal = find_on_screen(&mut app, "1 Terminal");
    click(&mut app, terminal);
    assert!(matches!(app.claude.tabs[3], Tab::Run(_)), "a click picks");
    assert!(screen_text(&mut app).contains("4 terminal"));
    press(&mut app, KeyCode::Char('t'), KeyModifiers::ALT);
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert_eq!(app.claude.tabs.len(), 4, "Esc closes the menu's tab");

    press(&mut app, KeyCode::Left, KeyModifiers::SHIFT);
    assert_eq!(app.claude.active, 2);
    press(&mut app, KeyCode::Right, KeyModifiers::SHIFT);
    press(&mut app, KeyCode::Right, KeyModifiers::SHIFT);
    assert_eq!(app.claude.active, 0, "wraps around");

    press(&mut app, KeyCode::Char('t'), KeyModifiers::ALT);
    press(&mut app, KeyCode::Char('a'), KeyModifiers::NONE);
    let (tabs, active) = app.claude.saved();
    assert_eq!(
        tabs[active].0.name(),
        "amp",
        "a letter starts the tenth choice"
    );
}

#[test]
fn f1_lists_every_command_and_runs_the_one_picked() {
    let mut app = test_app();
    app.set_focus(Focus::Claude);
    press(&mut app, KeyCode::F(1), KeyModifiers::NONE);
    let Some(Modal::Pick { items, .. }) = &app.modal else {
        panic!("expected the commands")
    };
    let offered = commands::COMMANDS.iter().filter(|c| app.offers(c)).count();
    assert_eq!(items.len(), offered, "all but the window's own");
    assert!(offered < commands::COMMANDS.len());
    assert!(
        items
            .iter()
            .any(|item| item.contains("Close the focused tab") && item.ends_with("Alt+W"))
    );
    type_text(&mut app, "back into the previous pane");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(app.modal.is_none());
    assert_eq!(app.focus, Focus::Editor, "the command ran");

    press(&mut app, KeyCode::F(1), KeyModifiers::NONE);
    type_text(&mut app, "changes: compare");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(
        (app.focus, app.left),
        (Focus::Files, CHANGES),
        "it went where its key works"
    );
}

fn render(app: &mut App, width: u16, height: u16) -> ScreenBuffer {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| app.draw(frame)).unwrap();
    terminal.backend().buffer().clone()
}

fn row_text(buffer: &ScreenBuffer, row: u16) -> String {
    (0..buffer.area.width)
        .map(|x| buffer[(x, row)].symbol())
        .collect()
}

/// The footer's text, and the style of the cell where `text` starts in it.
fn footer_cell(app: &mut App, width: u16, text: &str) -> (String, Style) {
    let buffer = render(app, width, 30);
    let footer = row_text(&buffer, 29);
    let column = footer[..footer
        .find(text)
        .unwrap_or_else(|| panic!("{text}: {footer}"))]
        .chars()
        .count() as u16;
    (footer, buffer[(column, 29)].style())
}

fn some_quotes() -> Vec<market::Quote> {
    let mut eur = market::quote("EUR", 1.085, 0.1);
    eur.decimals = 4;
    let mut sp500 = market::quote("SP500", 7258.07, 0.001);
    sp500.open = false;
    vec![market::quote("BTC", 48111.61, -2.986), eur, sp500]
}

#[test]
fn footer_quotes_point_their_way_and_gray_out_when_closed_or_old() {
    let mut app = test_app();
    app.handle(Event::Quotes(app.timeframe, Some(some_quotes())));
    let (footer, fall) = footer_cell(&mut app, 220, "▼2.99%");
    assert!(
        footer.contains(" BTC 48,111.61 ▼2.99%  EUR 1.0850 ▲0.10%  SP500 7,258.07 0.00% "),
        "{footer}"
    );
    assert_eq!(fall.fg, Some(theme::FALL));
    assert_eq!(footer_cell(&mut app, 220, "▲0.10%").1.fg, Some(theme::RISE));
    assert_eq!(
        footer_cell(&mut app, 220, "0.00%").1.fg,
        Some(theme::MUTED),
        "flat"
    );
    assert_eq!(
        footer_cell(&mut app, 220, "BTC").1.fg,
        Some(theme::MUTED),
        "labels"
    );
    assert_eq!(
        footer_cell(&mut app, 220, "48,111").1.fg,
        Some(Color::Reset)
    );
    assert_eq!(
        footer_cell(&mut app, 220, "7,258").1.fg,
        Some(theme::MUTED),
        "SP500's market is closed"
    );

    app.handle(Event::Quotes(app.timeframe, None));
    assert_eq!(
        footer_cell(&mut app, 220, "▼2.99%").1.fg,
        Some(theme::FALL),
        "one failed request keeps the quotes as they are"
    );
    app.quotes_at = Instant::now().checked_sub(QUOTES_STALE * 2);
    assert_eq!(
        footer_cell(&mut app, 220, "▼2.99%").1.fg,
        Some(theme::MUTED),
        "old"
    );

    app.message = Some("Saved.".into());
    let (footer, message) = footer_cell(&mut app, 220, "Saved.");
    assert!(!footer.contains("BTC"), "a message takes their place");
    assert_eq!(message.fg, Some(theme::NOTE));
    app.focus = Focus::Claude;
    app.claude.scroll_mode = true;
    app.message = None;
    let (_, keys) = footer_cell(&mut app, 220, "SCROLL MODE");
    assert_eq!(keys.fg, Some(theme::MUTED), "a mode's keys");
    app.claude.scroll_mode = false;
    app.focus = Focus::Files;
    app.message = None;

    app.quotes.clear();
    assert!(
        footer_cell(&mut app, 220, "markets offline")
            .0
            .contains("Keys ▴")
    );
    app.quotes_failed = false;
    app.handle(Event::Quotes(app.timeframe, Some(some_quotes())));
    app.set_show_quotes(false);
    let footer = row_text(&render(&mut app, 220, 30), 29);
    assert!(!footer.contains("BTC"), "{footer}");
    app.set_show_quotes(true);
}

#[test]
fn the_ticker_opens_markets_where_a_quote_opens_its_page_and_quotes_turn_off() {
    let mut app = test_app();
    app.handle(Event::Quotes(app.timeframe, Some(some_quotes())));
    screen_text(&mut app);
    let ticker = find_on_screen(&mut app, "BTC 48,111.61");
    click(&mut app, ticker);
    let Some(Modal::Pick {
        items,
        title,
        then: Then::Popover(Popover::Markets),
        ..
    }) = &app.modal
    else {
        panic!("the Markets popover")
    };
    assert!(title.starts_with("Markets · updated"), "{title}");
    assert_eq!(
        [0, 1, 2].map(|row| items[row].trim_end()),
        [
            "BTC   48,111.61  ▼2.99%  Bitcoin in US dollars",
            "EUR      1.0850  ▲0.10%  EUR/USD",
            "SP500  7,258.07  0.00%   S&P 500 · closed",
        ]
    );
    app.quotes.push(market::quote("STOXX50", 5981.21, -2.28));
    let stoxx = app.markets_rows()[3].clone();
    assert!(
        stoxx.starts_with("STOXX50  5,981.21"),
        "a space before the price: {stoxx}"
    );
    app.quotes.pop();
    let screen = screen_text(&mut app);
    assert!(screen.contains(&format!("✓ {SHOW_QUOTES}")), "{screen}");
    let (column, row) = find_on_screen(&mut app, "▲0.10%  EUR/USD");
    assert_eq!(
        render(&mut app, 140, 40)[(column, row)].fg,
        theme::RISE,
        "the rows' changes are colored too, but for the selected one's"
    );

    // News while it's open shows in it.
    let mut moved = some_quotes();
    moved[0].change = 1.5;
    app.handle(Event::Quotes(app.timeframe, Some(moved)));
    assert!(screen_text(&mut app).contains("▲1.50%  Bitcoin"));
    app.handle(Event::Quotes(app.timeframe, None));
    assert!(screen_text(&mut app).contains("Markets · offline, from"));

    type_text(&mut app, "bitcoin");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(app.modal.is_none());
    assert_eq!(
        app.message.as_deref(),
        Some("Opening https://finance.yahoo.com/quote/BTC-USD")
    );

    let markets = commands::popover_command(Popover::Markets);
    app.run_command(markets);
    let toggle = find_on_screen(&mut app, SHOW_QUOTES);
    click(&mut app, toggle);
    assert!(!app.show_quotes);
    assert_eq!(app.servers.config["market_quotes"], false);
    assert!(app.modal.is_some(), "a setting keeps it open");
    assert!(screen_text(&mut app).contains(&format!("  {SHOW_QUOTES}")));
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    let footer = row_text(&render(&mut app, 140, 40), 39);
    assert!(!footer.contains("BTC"), "{footer}");
    app.set_show_quotes(true);
}

#[test]
fn the_markets_tabs_pick_the_timeframe_of_the_changes() {
    let mut app = test_app();
    let label = |app: &App| market::TIMEFRAMES[app.timeframe].0;
    app.handle(Event::Quotes(app.timeframe, Some(some_quotes())));
    app.run_command(commands::popover_command(Popover::Markets));
    let screen = screen_text(&mut app);
    assert!(
        screen.contains(" H1  H4  D1  WK  MN  QT  ST  YR  Y3  Y5  Y10 "),
        "{screen}"
    );
    let week = find_on_screen(&mut app, "WK  MN");
    click(&mut app, week);
    assert_eq!(label(&app), "WK");
    assert_eq!(app.servers.config["market_timeframe"], "WK");
    assert!(
        screen_text(&mut app).contains("Loading quotes..."),
        "today's changes are gone"
    );
    app.handle(Event::Quotes(market::D1, Some(some_quotes())));
    assert!(
        screen_text(&mut app).contains("Loading quotes..."),
        "today's came too late"
    );
    let mut quotes = some_quotes();
    quotes[0].change = 12.5;
    app.handle(Event::Quotes(app.timeframe, Some(quotes)));
    assert!(screen_text(&mut app).contains("▲12.50%  Bitcoin"));

    press(&mut app, KeyCode::Right, KeyModifiers::NONE);
    assert_eq!(label(&app), "MN");
    app.handle(Event::Quotes(app.timeframe, Some(some_quotes())));
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    let footer = row_text(&render(&mut app, 220, 30), 29);
    assert!(footer.contains(" MN BTC 48,111.61 ▼2.99% "), "{footer}");
    for _ in 0..20 {
        app.step_tab(false);
    }
    assert_eq!(label(&app), "MN", "only in the Markets popover");
    app.run_command(commands::popover_command(Popover::Markets));
    for _ in 0..20 {
        press(&mut app, KeyCode::Left, KeyModifiers::NONE);
    }
    assert_eq!(label(&app), "H1", "it stops at the first");
}

#[test]
fn the_markets_buttons_pick_the_category_and_stay_under_the_mouse() {
    let mut app = test_app();
    let all: Vec<_> = (market::SYMBOLS.iter())
        .map(|&(label, ..)| market::quote(label, 1.0, 1.0))
        .collect();
    app.handle(Event::Quotes(app.timeframe, Some(all.clone())));
    app.run_command(commands::popover_command(Popover::Markets));
    let buttons = " All  Stocks  Bonds  Options  FX  Crypto  Energy  Metals  Crops ";
    let at = find_on_screen(&mut app, buttons);
    let crypto = find_on_screen(&mut app, "Crypto  Energy");
    press(&mut app, KeyCode::Down, KeyModifiers::NONE);
    click(&mut app, crypto);
    let screen = screen_text(&mut app);
    for (label, _, name, category) in market::SYMBOLS {
        let shown = app.markets_rows().iter().any(|row| row.contains(name));
        assert_eq!(shown, category == "Crypto", "{label}");
    }
    assert!(screen.contains("TRON in US dollars"), "{screen}");
    assert!(screen.contains(SHOW_QUOTES), "the setting stays: {screen}");
    assert_eq!(
        app.picked_quote().map(|q| q.label),
        Some("BTC"),
        "the first"
    );
    assert_eq!(find_on_screen(&mut app, buttons), at, "with fewer rows too");

    // What's typed looks in the category, and news keeps to it.
    type_text(&mut app, "tron");
    app.handle(Event::Quotes(app.timeframe, Some(all)));
    assert_eq!(app.picked_quote().map(|q| q.label), Some("TRX"));
    assert_eq!(find_on_screen(&mut app, buttons), at);
    for _ in 0.."tron".len() {
        press(&mut app, KeyCode::Backspace, KeyModifiers::NONE);
    }

    let picked = |app: &App| market::CATEGORIES[app.category];
    press(&mut app, KeyCode::Tab, KeyModifiers::NONE);
    assert_eq!(picked(&app), "Energy");
    press(&mut app, KeyCode::BackTab, KeyModifiers::SHIFT);
    press(&mut app, KeyCode::BackTab, KeyModifiers::SHIFT);
    assert_eq!(picked(&app), "FX");
    for _ in 0..5 {
        press(&mut app, KeyCode::Tab, KeyModifiers::NONE);
    }
    assert_eq!(picked(&app), "All", "round from the last");
    assert_eq!(app.markets_rows().len(), market::SYMBOLS.len() + 1);

    // That was in the middle, as nothing was drawn yet. Above the ticker they stay put too.
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    let ticker = find_on_screen(&mut app, "VIX 1.00");
    click(&mut app, ticker);
    let above = find_on_screen(&mut app, buttons);
    assert_ne!(above, at);
    for _ in market::CATEGORIES {
        press(&mut app, KeyCode::Tab, KeyModifiers::NONE);
        assert_eq!(find_on_screen(&mut app, buttons), above);
    }
}

#[test]
fn the_quote_under_the_mouse_in_markets_shows_its_chart_beside_it() {
    let mut app = test_app();
    let mut quotes = some_quotes();
    quotes[0].chart = vec![(0.0, 50_000.0), (1800.0, 47_000.0), (3600.0, 48_111.61)];
    quotes[1].chart = vec![(0.0, 1.08), (3600.0, 1.085)];
    app.handle(Event::Quotes(app.timeframe, Some(quotes)));
    app.run_command(commands::popover_command(Popover::Markets));
    let screen = screen_text(&mut app);
    assert!(
        screen.contains("Bitcoin in US dollars · D1 ▼2.99%"),
        "{screen}"
    );
    for label in ["50,000.00", "47,000.00", "1 h ago", "now"] {
        assert!(screen.contains(label), "{label}: {screen}");
    }
    assert!(
        screen
            .chars()
            .any(|c| ('\u{2801}'..='\u{28ff}').contains(&c)),
        "a line of braille dots"
    );

    let eur = find_on_screen(&mut app, "EUR      1.0850");
    mouse(&mut app, MouseEventKind::Moved, eur);
    let screen = screen_text(&mut app);
    assert!(screen.contains("EUR/USD · D1 ▲0.10%"), "{screen}");
    assert!(!screen.contains("Bitcoin in US dollars · D1"));
    press(&mut app, KeyCode::Right, KeyModifiers::NONE);
    let mut quotes = some_quotes();
    quotes[1].chart = vec![(0.0, 1.0), (7.0 * 86400.0, 1.085)];
    app.handle(Event::Quotes(app.timeframe, Some(quotes)));
    let screen = screen_text(&mut app);
    assert!(
        screen.contains("EUR/USD · WK ▲0.10%") && screen.contains("7 d ago"),
        "EUR stays picked through the switch: {screen}"
    );
    press(&mut app, KeyCode::Down, KeyModifiers::NONE);
    assert!(
        !screen_text(&mut app).contains(" · WK "),
        "SP500 has no prices to draw"
    );
    press(&mut app, KeyCode::Down, KeyModifiers::NONE);
    assert!(
        !screen_text(&mut app).contains(" · WK "),
        "nor does the setting"
    );
}

#[test]
fn the_footer_fits_every_width_and_its_items_line_up_with_their_text() {
    let (mut app, dir) = app_in("footer-widths");
    app.branch = Some("feature/a-rather-long-branch-name-for-the-footer".into());
    app.upstream = Some((12, 3));
    app.repo = true;
    app.status = vec![(" M".into(), dir.join("a.txt"))];
    app.update = Some("v9.9.9".into());
    let mut quotes = Vec::new();
    for (i, &(label, ..)) in market::SYMBOLS.iter().enumerate() {
        quotes.push(market::quote(
            label,
            10f64.powi(i as i32 % 7),
            i as f64 - 5.5,
        ));
    }
    app.handle(Event::Quotes(app.timeframe, Some(quotes)));
    let long = "a message far longer than any footer could ever hope to show ".repeat(6);
    for message in [None, Some("Saved."), Some(long.as_str())] {
        app.message = message.map(str::to_owned);
        for height in [1, 2, 3, 12] {
            for width in 0..=260 {
                let buffer = render(&mut app, width, height);
                let mut right = 0;
                for (command, rect) in &app.footer {
                    assert_eq!(rect.y, height - 1, "on the last row");
                    assert!(rect.x >= right, "{width}: {} overlaps", command.name);
                    assert!(rect.right() <= width, "{width}: {} is cut", command.name);
                    right = rect.right();
                    let text: String = (rect.x..rect.right())
                        .map(|x| buffer[(x, rect.y)].symbol())
                        .collect();
                    // What it runs is what it shows: a button, the branch info or the
                    // version, cut short at most. The ticker is checked below.
                    let buttons = (commands::FOOTER.iter())
                        .filter(|(_, name)| *name == command.name)
                        .flat_map(|(label, _)| [format!(" {label} ▴ "), format!(" {label} ")]);
                    let info = (app.project_info().into_iter())
                        .filter(|&(_, kind)| commands::popover_command(kind).name == command.name)
                        .map(|(span, _)| span.content.into_owned());
                    let mut shown = buttons.chain(info);
                    assert!(
                        command.name == commands::popover_command(Popover::Markets).name
                            || shown.any(|item| item.starts_with(&text)),
                        "{width}: {} shows {text:?}",
                        command.name
                    );
                }
            }
        }
    }
    // At any width, every quote has its turn.
    app.message = None;
    let footer = row_text(&render(&mut app, 260, 10), 9);
    assert!(
        footer.contains(" ⎇ feature/a-rather-long-b… ↑12 ↓3"),
        "{footer}"
    );
    for width in [185, 200] {
        let mut seen = BTreeSet::new();
        for tick in 0..(QUOTE_TURN * market::SYMBOLS.len() as u32) {
            app.ticks = tick;
            let footer = row_text(&render(&mut app, width, 10), 9);
            for (label, ..) in market::SYMBOLS {
                if footer.contains(&format!(" {label} ")) {
                    seen.insert(label);
                }
            }
        }
        assert_eq!(seen.len(), market::SYMBOLS.len(), "{width}: {seen:?}");
    }
    let footer = row_text(&render(&mut app, 260, 10), 9);
    assert!(footer.ends_with("  update v9.9.9 ▴ "), "{footer}");
}

#[test]
fn the_mouse_lights_up_the_footer_item_under_it() {
    let mut app = test_app();
    screen_text(&mut app);
    let theme_button = find_on_screen(&mut app, " Theme ▴");
    let mouse = |(column, row): (u16, u16)| {
        Event::Input(TermEvent::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }))
    };
    let style = |app: &mut App| render(app, 140, 40)[(theme_button.0 + 1, theme_button.1)].style();
    assert_eq!(style(&mut app).fg, Some(Color::Reset));
    app.needs_draw = false;
    app.handle(mouse((theme_button.0 + 2, theme_button.1)));
    assert!(app.needs_draw);
    let lit = style(&mut app);
    assert_eq!(lit.fg, Some(theme::accent()));
    assert!(lit.add_modifier.contains(Modifier::BOLD));
    app.needs_draw = false;
    app.handle(mouse((theme_button.0 + 3, theme_button.1)));
    assert!(!app.needs_draw, "the same button");
    app.handle(mouse((theme_button.0, 2)));
    assert!(app.needs_draw && app.hover.is_none());
    assert_eq!(style(&mut app).fg, Some(Color::Reset));
}

#[test]
fn the_footer_shows_the_project_and_the_theme_popover_tries_colors_out() {
    let (mut app, dir) = app_in("footer");
    app.branch = Some("feat/x".into());
    app.upstream = Some((2, 1));
    app.repo = true;
    app.status = vec![(" M".into(), dir.join("a.txt"))];
    let screen = screen_text(&mut app);
    let version = format!("v{} ▴", env!("CARGO_PKG_VERSION"));
    for text in [
        "⎇ feat/x ↑2 ↓1",
        "● 1 changed",
        "Keys ▴",
        "Theme ▴",
        &version,
    ] {
        assert!(screen.contains(text), "{text}");
    }

    let name = dir.file_name().unwrap().to_string_lossy().into_owned();
    let (column, row) = find_on_screen(&mut app, &format!(" {name} "));
    assert_eq!(row, 0, "the name is on the top border");
    assert!(
        (app.areas.editor.x..app.areas.editor.right()).contains(&column),
        "of the editor"
    );

    let theme = find_on_screen(&mut app, "Theme ▴");
    click(&mut app, theme);
    let Some(Modal::Pick {
        items,
        anchor: Some(_),
        then: Then::Popover(Popover::Theme),
        ..
    }) = &app.modal
    else {
        panic!("expected the themes and accents above the button")
    };
    assert!(items.contains(&"Theme: Netrunner".to_owned()));
    assert!(items.contains(&"Accent: Magenta".to_owned()));
    screen_text(&mut app);
    assert_eq!(app.modal_area.bottom(), theme.1, "right above its button");

    // It starts on the terminal's own colors. Moving tries the next theme out, the last one
    // above it, and Esc puts the saved colors back.
    press(&mut app, KeyCode::Up, KeyModifiers::NONE);
    let last = theme::THEMES[theme::THEMES.len() - 1].0;
    assert_eq!(app.to_terminal, theme::sequence(last).unwrap());
    assert!(app.themed);
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert!(app.modal.is_none());
    assert!(
        app.to_terminal
            .ends_with(&theme::sequence(theme::OWN).unwrap())
    );
    assert!(!app.themed);
    assert!(app.servers.config["theme"].is_null(), "nothing was saved");

    click(&mut app, theme);
    type_text(&mut app, "netrunner");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    let netrunner = theme::sequence("Netrunner").unwrap();
    assert!(app.to_terminal.ends_with(&netrunner));
    assert!(app.themed, "the terminal's colors go back on quitting");
    assert_eq!(
        app.servers.config["theme"], "Netrunner",
        "and it's remembered"
    );
    assert!(app.modal.is_some(), "a setting keeps the popover open");
    assert!(screen_text(&mut app).contains("✓ Theme: Netrunner"));
    click(&mut app, theme);
    assert!(app.modal.is_none(), "its button closes it");
    assert!(app.to_terminal.ends_with(&netrunner), "keeping the choice");

    app.apply_setting(&format!("{THEME}{}", theme::OWN));
    assert!(!app.themed);
    assert!(
        app.to_terminal
            .ends_with(&theme::sequence(theme::OWN).unwrap())
    );
}

fn popover_open(app: &App) -> Option<Popover> {
    match &app.modal {
        Some(Modal::Pick {
            then: Then::Popover(kind),
            ..
        }) => Some(*kind),
        _ => None,
    }
}

#[test]
fn popovers_run_commands_change_settings_and_close_on_a_click_outside() {
    let (mut app, dir) = app_in("popovers");
    app.focus = Focus::Editor;
    let claude = find_on_screen(&mut app, "Claude ▴");
    click(&mut app, claude);
    let effort = find_on_screen(&mut app, "Effort: high");
    click(&mut app, effort);
    assert_eq!(app.claude.effort, "high", "for the next Claude tab");
    assert_eq!(app.servers.config["claude_effort"], "high");
    assert!(screen_text(&mut app).contains("✓ Effort: high"));

    let layout = find_on_screen(&mut app, "Layout ▴");
    click(&mut app, layout);
    assert_eq!(
        popover_open(&app),
        Some(Popover::Layout),
        "another button switches"
    );
    let hidden = find_on_screen(&mut app, SHOW_HIDDEN);
    click(&mut app, hidden);
    assert!(!app.files.show_hidden);
    assert_eq!(app.servers.config["show_hidden"], false);
    click(&mut app, (70, 5));
    assert!(app.modal.is_none(), "a click outside closes it");

    let at = find_on_screen(&mut app, "Keys ▴");
    click(&mut app, at);
    let Some(Modal::Pick { items, title, .. }) = &app.modal else {
        panic!("expected the keys")
    };
    assert_eq!(title, "Keys in 2 Editor");
    let has = |name: &str| items.iter().any(|item| item.starts_with(name));
    assert!(has("Editor: save") && has("Next tab, on into the next pane"));
    assert!(!has("Files: new file"), "only the focused pane's");
    assert!(!has("Show the keys"), "and only commands with keys");

    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    click(&mut app, layout);
    type_text(&mut app, "zoom");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(app.zoom, "a command's row runs it");
    assert!(app.modal.is_none());
    press(&mut app, KeyCode::Char('z'), KeyModifiers::ALT);

    app.focus = Focus::Files;
    type_text(&mut app, ".");
    assert!(app.files.show_hidden);
    assert_eq!(
        app.servers.config["show_hidden"], true,
        "the Explorer's . is remembered too"
    );

    let version = format!("v{} ▴", env!("CARGO_PKG_VERSION"));
    let at = find_on_screen(&mut app, &version);
    click(&mut app, at);
    assert_eq!(popover_open(&app), Some(Popover::Kalipso));
    let at = find_on_screen(&mut app, AUTO_UPDATE);
    click(&mut app, at);
    assert!(!app.auto_update);
    assert_eq!(app.servers.config["auto_update"], false);
    app.handle(Event::Update("v9.0.0".into()));
    assert!(app.update.is_none(), "no update is offered");

    let (tx, _rx) = mpsc::sync_channel(8);
    let mut again = App::new(dir.clone(), tx);
    again.servers.config = app.servers.config.clone();
    let again = again.with_saved_settings();
    assert_eq!(again.claude.effort, "high", "settings come back next time");
    assert!(again.files.show_hidden && !again.auto_update);
    app.apply_setting(AUTO_UPDATE);
    assert!(update::ENABLED.load(std::sync::atomic::Ordering::Relaxed));
    drop((app, again));
}

#[test]
fn the_stats_popover_fills_in_when_counted() {
    let mut app = test_app();
    app.open_popover(Popover::Stats);
    let rows = |app: &App| match &app.modal {
        Some(Modal::Pick { items, .. }) => items.clone(),
        _ => Vec::new(),
    };
    assert!(rows(&app).iter().any(|row| row.starts_with("Problems")));
    assert!(rows(&app).contains(&"Counting...".to_owned()));
    app.handle(Event::Stats(vec![stats::row("Files", 3)]));
    assert!(rows(&app).contains(&stats::row("Files", 3)));
    assert!(!rows(&app).contains(&"Counting...".to_owned()));
}

#[test]
fn the_stats_popover_has_machine_and_kalipso_tabs_of_small_charts() {
    let mut app = test_app();
    app.open_popover(Popover::Stats);
    assert!(screen_text(&mut app).contains(" Repo  Machine  Kalipso "));
    press(&mut app, KeyCode::Right, KeyModifiers::NONE);
    assert_eq!(app.stats_tab, stats::MACHINE);
    assert!(
        screen_text(&mut app).contains("Measuring..."),
        "until it's sampled"
    );

    let tile = |title, value: &str, lines: &[&str]| stats::Tile {
        title,
        value: value.into(),
        detail: "load 0.5".into(),
        history: vec![10, 50, 100],
        max: 100,
        lines: lines.iter().map(|line| line.to_string()).collect(),
    };
    app.handle(Event::Usage(stats::Usage {
        machine: vec![tile("CPU", "42%", &[]), tile("RAM", "61%", &[])],
        kalipso: vec![tile("Programs", "by RAM", &["wezterm-gui   512M"])],
    }));
    let screen = screen_text(&mut app);
    for wanted in [" CPU ", "42%", "load 0.5", " RAM ", "61%", "█"] {
        assert!(screen.contains(wanted), "{wanted}: {screen}");
    }
    assert!(!screen.contains("wezterm-gui"), "that's the Kalipso tab's");

    let kalipso = find_on_screen(&mut app, "Kalipso ");
    click(&mut app, kalipso);
    assert_eq!(app.stats_tab, stats::KALIPSO);
    let screen = screen_text(&mut app);
    assert!(screen.contains(" Programs ") && screen.contains("wezterm-gui   512M"));
    for _ in 0..5 {
        press(&mut app, KeyCode::Left, KeyModifiers::NONE);
    }
    assert_eq!(app.stats_tab, stats::REPO, "it stops at the first");
    assert!(
        screen_text(&mut app).contains("Problems"),
        "the Repo tab's rows"
    );
}

#[test]
fn a_message_clears_by_itself_after_a_few_seconds() {
    let mut app = test_app();
    app.open_url("https://example.com".into());
    assert_eq!(app.message.as_deref(), Some("Opening https://example.com"));
    for _ in 0..MESSAGE_SECONDS {
        app.handle(Event::Tick);
    }
    assert!(
        app.message.is_some(),
        "it shows for {MESSAGE_SECONDS} seconds"
    );
    app.message = Some("Something else".into());
    app.handle(Event::Tick);
    assert!(app.message.is_some(), "a new message starts over");
    for _ in 0..MESSAGE_SECONDS {
        app.handle(Event::Tick);
    }
    assert_eq!(app.message, None, "then it goes, without a key press");
}

#[test]
fn tab_line_keeps_the_active_tab_visible_when_crowded() {
    let titles: Vec<String> = (0..10).map(|i| format!("tab-number-{i}")).collect();
    let area = Rect::new(5, 2, 40, 1);
    let (line, hits) = tab_line(&titles, &[], 9, area);
    let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
    assert!(text.contains("tab-number-9"));
    assert!(!text.contains("tab-number-0"));
    assert!(text.starts_with('…') && !text.ends_with('…'), "{text}");
    assert_eq!(hits.at(5, 2), Some(7), "the … goes to the tab just before");
    assert_eq!(
        hits.at(6, 2),
        Some(8),
        "14-column tabs: only 8 and 9 fit in 40 columns, after the …"
    );
    assert_eq!(hits.at(5, 3), None);

    let (line, hits) = tab_line(&titles, &[], 0, area);
    let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
    assert_eq!(
        text, " tab-number-0  tab-number-1 …",
        "the rest are cut off"
    );
    assert_eq!(hits.at(5 + 28, 2), Some(2));
}

#[test]
fn tab_line_puts_a_mark_after_its_title() {
    let titles = vec!["1 claude".to_owned(), "2 codex".to_owned()];
    let marks = [
        Span::styled("?", Style::new().fg(Color::Black).bg(Color::Yellow)),
        Span::styled("✓", Style::new().fg(Color::Green)),
    ];
    let (line, hits) = tab_line(&titles, &marks, 1, Rect::new(0, 0, 40, 1));
    let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
    assert_eq!(text, " 1 claude ?  2 codex ✓ ");
    assert_eq!(hits.at(11, 0), Some(0), "a mark is part of its tab");
    assert_eq!(hits.at(12, 0), Some(1));
    let style = |icon: &str| line.spans.iter().find(|s| s.content == icon).unwrap().style;
    assert_eq!(style("?").bg, Some(Color::Yellow));
    assert_eq!(
        style("✓").fg,
        Some(Color::Black),
        "the active tab's own colors"
    );
}

#[test]
fn the_window_hears_what_the_agents_are_doing() {
    let mut app = test_app();
    app.claude.new_tab(Kind::Shell, None).unwrap();
    let id = match &app.claude.tabs[0] {
        term::Tab::Run(term) => term.id(),
        term::Tab::Menu { .. } => unreachable!(),
    };
    let report = |state: &str| Event::PtyOutput {
        id,
        bytes: format!("\x1b]7501;state={state}\x07").into_bytes(),
    };
    app.handle(report("blocked"));
    assert!(
        !app.to_terminal.contains("KALIPSO_AGENTS"),
        "only to the Kalipso window"
    );

    app.in_window = true;
    app.handle(Event::Tick);
    assert!(
        app.to_terminal
            .contains(&theme::user_var("KALIPSO_AGENTS", "1 0 0 0"))
    );
    app.to_terminal.clear();
    app.handle(Event::Tick);
    assert!(
        !app.to_terminal.contains("KALIPSO_AGENTS"),
        "only when it changes"
    );
    app.handle(report("done"));
    assert_eq!(
        app.to_terminal,
        theme::user_var("KALIPSO_AGENTS", "0 0 1 0")
    );
}

fn alt(code: KeyCode) -> Event {
    Event::Input(TermEvent::Key(KeyEvent::new(code, KeyModifiers::ALT)))
}

#[test]
fn ctrl_b_hides_the_files_and_going_to_them_brings_them_back() {
    let mut app = test_app();
    let ctrl_b = |app: &mut App| press(app, KeyCode::Char('b'), KeyModifiers::CONTROL);
    ctrl_b(&mut app);
    assert!(app.hide_files);
    assert_eq!(app.focus, Focus::Editor, "focus leaves the hidden pane");
    screen_text(&mut app);
    assert!(app.areas.files.is_empty());
    app.handle(alt(KeyCode::Left));
    assert!(!app.hide_files && app.focus == Focus::Files);
    app.focus = Focus::Claude;
    ctrl_b(&mut app);
    assert!(!app.hide_files, "Ctrl+B belongs to Claude in its pane");
}

#[test]
fn layouts_show_hidden_panes_end_a_zoom_and_the_default_resets_everything() {
    let mut app = test_app();
    app.focus = Focus::Claude;
    app.apply_setting(SHOW_TERMINAL);
    assert!(app.hide_claude);
    assert_eq!(app.focus, Focus::Editor, "focus leaves the hidden pane");
    press(&mut app, KeyCode::Char('b'), KeyModifiers::CONTROL);
    app.zoom = true;
    let (default, halves) = (LAYOUTS[0].0, LAYOUTS[3].0);
    assert_eq!(app.is_set(default), Some(false));

    app.apply_setting(halves);
    assert!(app.hide_files && !app.hide_claude && !app.zoom);
    assert_eq!(app.is_set(halves), Some(true));
    assert_eq!(app.is_set(default), Some(false));

    app.apply_setting(default);
    assert!(!app.hide_files && !app.hide_claude && !app.zoom);
    assert_eq!(
        (app.files_width, app.claude_width),
        saved_widths(&Value::Null)
    );
    assert_eq!(app.is_set(default), Some(true));
    screen_text(&mut app);
    assert!(!app.areas.files.is_empty() && !app.areas.claude.is_empty());
}

#[test]
fn alt_minus_splits_the_terminal_pane_and_alt_arrows_go_between_its_halves() {
    let mut app = test_app();
    screen_text(&mut app); // Its first tab starts.
    app.focus = Focus::Claude;
    app.in_window = true;
    app.to_terminal.clear();
    app.handle(alt(KeyCode::Char('-')));
    assert_eq!(app.claude.half(), Some("below"));
    assert_eq!(app.is_set(SPLIT_TERMINAL), Some(true));
    assert!(
        (app.to_terminal).contains("SetUserVar=KALIPSO_SPLIT=YmVsb3c=\x07"),
        "the window hears that Alt+↑ stays in Kalipso: {:?}",
        app.to_terminal
    );
    app.handle(alt(KeyCode::Up));
    assert_eq!((app.claude.active, app.claude.half()), (0, Some("above")));
    app.handle(alt(KeyCode::Down));
    assert_eq!(app.claude.half(), Some("below"));

    app.to_terminal.clear();
    app.focus = Focus::Editor;
    app.handle(alt(KeyCode::Up));
    assert_eq!(
        app.claude.half(),
        Some("below"),
        "only in the Terminal pane"
    );
    assert!((app.to_terminal).contains("KALIPSO_SPLIT=\x07"));

    app.open_popover(Popover::Layout);
    let Some(Modal::Pick { items, .. }) = app.modal.take() else {
        panic!("expected the Layout popover")
    };
    assert!(
        items.contains(&format!("{SPLIT_TERMINAL}  Alt+-")),
        "{items:?}"
    );
    app.run_command(commands::named(SPLIT_TERMINAL).unwrap());
    assert_eq!(app.focus, Focus::Claude);
    assert_eq!(app.is_set(SPLIT_TERMINAL), Some(false));
    assert_eq!(app.claude.tabs.len(), 2, "both tabs stay open");
}

#[test]
fn window_opacity_is_offered_in_the_kalipso_window_and_sent_to_it() {
    let mut app = test_app();
    let opacity_rows = |app: &mut App| {
        app.open_popover(Popover::Layout);
        let Some(Modal::Pick { items, .. }) = app.modal.take() else {
            panic!("expected the Layout popover")
        };
        items
            .into_iter()
            .filter(|item| item.starts_with(OPACITY))
            .count()
    };
    app.in_window = false;
    assert_eq!(opacity_rows(&mut app), 0, "other terminals can't change it");
    app.in_window = true;
    assert_eq!(opacity_rows(&mut app), OPACITIES.len());
    assert_eq!(app.is_set("Window opacity: 70% (default)"), Some(true));

    app.to_terminal.clear();
    app.apply_setting("Window opacity: 85%");
    assert_eq!(app.is_set("Window opacity: 85%"), Some(true));
    assert_eq!(app.servers.config["opacity"], 85);
    assert_eq!(
        app.to_terminal, "\x1b]1337;SetUserVar=KALIPSO_OPACITY=ODU=\x07",
        "base64 for 85"
    );
}

#[test]
fn alt_enter_s_full_screen_is_in_the_keys_and_layout_popovers_of_the_kalipso_window() {
    let mut app = test_app();
    let full = commands::named(FULL_SCREEN).unwrap();
    assert_eq!(full.keys, "Alt+Enter");
    let offers = |app: &mut App, popover| {
        app.open_popover(popover);
        let Some(Modal::Pick { items, .. }) = app.modal.take() else {
            panic!("expected a popover")
        };
        items.contains(&full.item())
    };
    app.in_window = false;
    assert!(
        !offers(&mut app, Popover::Keys),
        "another terminal's own key"
    );
    assert!(!offers(&mut app, Popover::Layout));
    app.in_window = true;
    assert!(offers(&mut app, Popover::Keys));
    assert!(offers(&mut app, Popover::Layout));

    app.to_terminal.clear();
    app.run_command(full);
    assert_eq!(
        app.to_terminal,
        theme::user_var("KALIPSO_DO", "fullscreen 1")
    );
}

#[test]
fn alt_numbers_pick_a_tab_in_the_focused_pane_and_alt_arrows_walk_on() {
    let mut app = test_app();
    app.handle(alt(KeyCode::Char('2')));
    assert_eq!((app.focus, app.left), (Focus::Files, CHANGES));
    app.handle(alt(KeyCode::Char('9')));
    assert_eq!(app.left, CHANGES, "no ninth tab: nothing happens");

    app.set_focus(Focus::Editor);
    app.handle(alt(KeyCode::Char('t')));
    app.handle(alt(KeyCode::Char('t')));
    app.handle(alt(KeyCode::Char('1')));
    assert_eq!((app.focus, app.editor.active), (Focus::Editor, 0));
    app.handle(alt(KeyCode::Right));
    assert_eq!((app.focus, app.editor.active), (Focus::Editor, 1));
    app.handle(alt(KeyCode::Right));
    assert_eq!(app.focus, Focus::Claude, "on past the editor's last tab");
    app.handle(alt(KeyCode::Right));
    assert_eq!(
        (app.focus, app.left),
        (Focus::Files, 0),
        "round to the Files tab"
    );
    app.handle(alt(KeyCode::Left));
    app.handle(alt(KeyCode::Left));
    assert_eq!(
        (app.focus, app.editor.active),
        (Focus::Editor, 1),
        "back into the editor's last tab"
    );
}

#[test]
fn zoom_gives_focused_pane_everything_except_the_footer() {
    let area = Rect::new(0, 0, 100, 40);
    let areas = Areas::compute(area, Some(Focus::Claude), 0.18, 0.4);
    assert_eq!(areas.claude, Rect::new(0, 0, 100, 39));
    assert!(areas.files.is_empty() && areas.editor.is_empty());
}

#[test]
fn all_panes_render_with_titles() {
    let mut app = test_app();
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal.draw(|frame| app.draw(frame)).unwrap();
    let text = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect::<String>();
    for title in ["1 Explorer", "2 Editor", "3 Terminal"] {
        assert!(text.contains(title), "missing {title}");
    }
}

#[test]
fn project_search_opens_the_match_with_it_selected() {
    let (mut app, dir) = app_in("search");
    let (tx, rx) = mpsc::sync_channel(8);
    app.tx = tx;
    fs::create_dir(dir.join("src")).unwrap();
    fs::write(dir.join("src/a.rs"), "first\nthe needle: here\n").unwrap();
    fs::write(dir.join(".gitignore"), "skipped.txt\n").unwrap();
    fs::write(dir.join("skipped.txt"), "needle").unwrap();
    fs::write(dir.join(".env"), "needle=secret").unwrap();
    app.files.refresh();

    app.set_focus(Focus::Claude);
    press(&mut app, KeyCode::Char('f'), KeyModifiers::ALT);
    assert!(app.modal.is_none(), "Claude Code uses Alt+F");
    app.set_focus(Focus::Files);
    press(&mut app, KeyCode::Char('f'), KeyModifiers::ALT);
    type_text(&mut app, "needle");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    app.handle(rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap());

    let Some(Modal::Pick { items, title, .. }) = &app.modal else {
        panic!("expected results")
    };
    assert_eq!(title, "1 match for needle");
    assert_eq!(
        items,
        &["src/a.rs:2: the needle: here"],
        "ignored and private files stay out"
    );
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app.focus, Focus::Editor);
    assert_eq!(
        app.editor.doc().unwrap().buf.selected_text().as_deref(),
        Some("needle")
    );
    assert_eq!(app.editor.doc().unwrap().buf.selection().unwrap().0.line, 1);

    type_text(&mut app, "x");
    press(&mut app, KeyCode::Char('f'), KeyModifiers::ALT);
    type_text(&mut app, "zzzzz");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    app.handle(rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap());
    assert!(app.modal.is_none());
    assert_eq!(app.message.as_deref(), Some("No matches for zzzzz."));
}

#[test]
fn git_state_reaches_the_tree_and_the_gutter() {
    let (mut app, dir) = app_in("gitmarks");
    fs::create_dir(dir.join("sub")).unwrap();
    fs::write(dir.join("sub/a.txt"), "one\nnew line\nthree\n").unwrap();
    fs::write(dir.join("b.txt"), "b\n").unwrap();
    app.files.refresh();
    press(&mut app, KeyCode::Right, KeyModifiers::NONE);
    press(&mut app, KeyCode::Down, KeyModifiers::NONE);
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app.editor.known_bases(), [(dir.join("sub/a.txt"), None)]);

    let changes = [
        (dir.join("sub/a.txt"), git::Change::Modified),
        (dir.join("b.txt"), git::Change::Added),
    ]
    .into_iter()
    .collect();
    let snapshot = git::Snapshot {
        head: Some("abc".to_owned()),
        refs: String::new(),
        changes,
        bases: vec![(dir.join("sub/a.txt"), Some("one\ntwo\nthree\n".to_owned()))],
        status: Vec::new(),
        counts: Default::default(),
    };
    app.handle(Event::Git(Some(snapshot)));
    assert!(!app.git_running);
    assert_eq!(
        app.editor.known_bases(),
        [(dir.join("sub/a.txt"), Some("abc".to_owned()))],
        "not reloaded until HEAD moves"
    );

    let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
    terminal.draw(|frame| app.draw(frame)).unwrap();
    let rows: Vec<String> = (0..30)
        .map(|y| {
            (0..120)
                .map(|x| terminal.backend().buffer()[(x, y)].symbol().to_owned())
                .collect()
        })
        .collect();
    let row_with = |text: &str| {
        rows.iter()
            .find(|row| row.contains(text))
            .unwrap_or_else(|| panic!("{text}: {rows:#?}"))
    };
    // Marks sit just left of the Explorer's right border.
    let tree_row = |name: &str| {
        let width = app.areas.files.width as usize - 1;
        (rows.iter())
            .map(|row| row.chars().take(width).collect::<String>())
            .find(|row| row.contains(name))
            .unwrap_or_else(|| panic!("{name}: {rows:#?}"))
            .trim_end()
            .to_owned()
    };
    assert!(
        tree_row("sub").ends_with('•'),
        "folders show changes inside"
    );
    assert!(tree_row("a.txt").ends_with('M'), "{rows:#?}");
    assert!(tree_row("b.txt").ends_with('A'), "{rows:#?}");
    assert!(
        row_with("new line").contains("2▎new line"),
        "the changed line is marked"
    );
    assert!(row_with("one").contains("1 one"), "unchanged lines aren't");

    app.handle(Event::Git(None));
    terminal.draw(|frame| app.draw(frame)).unwrap();
    let text: String = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect();
    assert!(
        !text.contains("a.txt M"),
        "marks clear if the repository goes away"
    );
}

#[test]
fn open_files_and_tabs_are_saved_as_they_change_and_reopened() {
    let (mut app, dir) = app_in("session");
    fs::write(dir.join("a.txt"), "one\ntwo\nthree\n").unwrap();
    fs::write(dir.join("b.txt"), "b\n").unwrap();
    app.editor.open(&dir.join("a.txt")).unwrap();
    app.editor.go_to(2, |_| 3);
    app.editor.open_view("a diff".into(), "+x\n");
    app.editor.open(&dir.join("b.txt")).unwrap();
    let codex = Kind::all().find(|kind| kind.name() == "codex").unwrap();
    for kind in [Kind::Claude, Kind::Shell, codex] {
        app.claude.new_tab(kind, None).unwrap();
    }
    app.claude.cycle(-1);
    app.handle(Event::Tick);

    let path = session::file(&app.servers.config_path, &app.root);
    let read = || serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap();
    let saved = read();
    let id = saved["tabs"][0]["session"].as_str().unwrap().to_owned();
    assert!(claude::is_id(&id), "{saved}");
    assert_eq!(
        saved["tabs"][1],
        json!({"kind": "terminal", "session": null})
    );
    assert_eq!(saved["tabs"][2]["kind"], "codex");
    assert_eq!(saved["tab"], 1);
    let a = json!({"path": dir.join("a.txt").to_string_lossy(), "line": 2, "column": 3});
    assert_eq!(saved["files"][0], a);
    assert_eq!(
        saved["files"].as_array().unwrap().len(),
        2,
        "not the diff: {saved}"
    );
    assert_eq!(saved["file"], 1);

    // Another app opened on the same folder, with the same settings, gets it all back.
    let (tx, _rx) = mpsc::sync_channel(8);
    let mut again = App::new(dir.clone(), tx.clone());
    again.servers = Servers::with_config(dir.clone(), tx, app.servers.config_path.clone());
    fs::remove_file(dir.join("b.txt")).unwrap();
    again.restore_session();
    let (files, active) = again.editor.saved();
    assert_eq!(
        files,
        [(dir.join("a.txt"), editor::Pos { line: 2, col: 3 })]
    );
    assert_eq!(active, 0, "b.txt is gone, so a.txt is the one left");
    let (tabs, active) = again.claude.saved();
    let kinds: Vec<Kind> = tabs.iter().map(|(kind, ..)| *kind).collect();
    assert_eq!(kinds, [Kind::Claude, Kind::Shell, codex]);
    assert_eq!(
        tabs[0].1.as_deref(),
        Some(id.as_str()),
        "Claude's own conversation"
    );
    assert_eq!(active, 1);

    // Closing a tab is saved on the next tick.
    again.claude.close_tab();
    again.handle(Event::Tick);
    assert_eq!(read()["tabs"].as_array().unwrap().len(), 2);
}

#[test]
fn actions_that_dont_fit_their_row_wait_behind_its_ellipsis() {
    let (mut app, dir) = app_in("ellipsis");
    let out = std::process::Command::new("git")
        .current_dir(&dir)
        .args(["init", "-q", "-b", "main"])
        .output()
        .unwrap();
    assert!(out.status.success());
    app.handle(Event::Git(git::snapshot(&dir, &[])));
    app.set_focus(Focus::Files);
    app.set_left(CHANGES);

    // A narrow pane shows the first actions on one row, then a … for the rest.
    let screen = screen_text(&mut app);
    assert!(screen.contains("c Commit  P PR  …"), "{screen}");
    assert!(!screen.contains("Compare"), "{screen}");
    let (x, y) = find_on_screen(&mut app, "P PR  …");
    let (x, y) = (x + "P PR  ".len() as u16, y);
    click(&mut app, (x, y));
    let Some(Modal::Pick { items, then, .. }) = &app.modal else {
        panic!("the … opens a popover")
    };
    assert!(matches!(then, Then::Popover(Popover::Actions)));
    let rest: Vec<&str> = items
        .iter()
        .map(|item| item.split_whitespace().next().unwrap())
        .collect();
    assert_eq!(rest, ["Review", "Compare"]);

    // Picking one runs it, as its key would, beside the ….
    press(&mut app, KeyCode::Down, KeyModifiers::NONE);
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    let Some(Modal::Pick { items, .. }) = &app.modal else {
        panic!("Compare asks for a branch")
    };
    assert_eq!(items, &[UNCOMMITTED], "no commits yet, so no branches");
    screen_text(&mut app);
    assert_eq!(app.modal_area.y, y + 1);
}

#[test]
fn buttons_open_their_popups_beside_them_and_keys_do_the_same() {
    let (mut app, dir) = app_in("beside");
    let out = std::process::Command::new("git")
        .current_dir(&dir)
        .args(["init", "-q", "-b", "main"])
        .output()
        .unwrap();
    assert!(out.status.success());
    fs::write(dir.join("a.txt"), "").unwrap();
    app.handle(Event::Git(git::snapshot(&dir, &[])));
    app.set_focus(Focus::Files);
    app.set_left(CHANGES);
    app.files_width = 0.3; // Room for every action, Compare last.

    // A button high in a pane opens its popup below it, and the panes don't fade.
    let (x, y) = find_on_screen(&mut app, "b Compare");
    click(&mut app, (x, y));
    assert!(matches!(app.modal, Some(Modal::Pick { .. })));
    screen_text(&mut app);
    assert_eq!((app.modal_area.x, app.modal_area.y), (x, y + 1));
    let mut terminal = Terminal::new(TestBackend::new(140, 40)).unwrap();
    terminal.draw(|frame| app.draw(frame)).unwrap();
    let corner = terminal.backend().buffer()[(0, 0)].modifier;
    assert!(!corner.contains(Modifier::DIM));
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert!(app.modal.is_none() && app.anchor.is_none());

    // Its key opens it in the same place.
    press(&mut app, KeyCode::Char('b'), KeyModifiers::NONE);
    screen_text(&mut app);
    assert_eq!((app.modal_area.x, app.modal_area.y), (x, y + 1));
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);

    // Ctrl+P is the footer's Find, so the file list opens above that button.
    press(&mut app, KeyCode::Char('p'), KeyModifiers::CONTROL);
    let find = app.anchor.expect("by the Find button");
    screen_text(&mut app);
    assert_eq!(app.modal_area.bottom(), find.y, "right above the footer");
}

#[test]
fn popups_are_solid_so_the_panes_behind_do_not_show_through() {
    let (mut app, _) = app_in("solid");
    app.modal = Some(Modal::input("Search project", "", Then::SearchProject));
    let mut terminal = Terminal::new(TestBackend::new(140, 40)).unwrap();
    terminal.draw(|frame| app.draw(frame)).unwrap();
    let buffer = terminal.backend().buffer();
    let area = app.modal_area;
    assert!(!area.is_empty());
    for position in area.positions() {
        assert_eq!(buffer[position].bg, Color::Black, "{position:?}");
    }
    assert_eq!(buffer[(area.x, area.y)].fg, theme::accent());
    let bottom: String = (area.x..area.right())
        .map(|x| buffer[(x, area.bottom() - 1)].symbol())
        .collect();
    assert!(bottom.contains("Enter ok  Esc cancel"), "{bottom}");
    let behind = buffer[(0, 0)].modifier;
    assert!(behind.contains(Modifier::DIM), "the panes behind fade");
    assert!(!buffer[(area.x, area.y)].modifier.contains(Modifier::DIM));

    // A footer popover is a small menu, so it leaves the panes as they are.
    let anchor = Some(Rect::new(10, 39, 8, 1));
    let items = vec!["one".to_owned()];
    app.modal = Some(Modal::popover(
        Popover::Theme,
        "Theme".into(),
        items,
        anchor,
    ));
    terminal.draw(|frame| app.draw(frame)).unwrap();
    let buffer = terminal.backend().buffer();
    assert!(!buffer[(0, 0)].modifier.contains(Modifier::DIM));
}

fn screen_text(app: &mut App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(140, 40)).unwrap();
    terminal.draw(|frame| app.draw(frame)).unwrap();
    let buffer = terminal.backend().buffer();
    buffer.content().iter().map(|cell| cell.symbol()).collect()
}

#[test]
fn the_changes_tab_picks_files_compares_branches_and_runs_git_actions_once_confirmed() {
    let (mut app, dir) = app_in("gitactions");
    let (tx, rx) = mpsc::sync_channel(64);
    app.tx = tx;
    let git_in = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .current_dir(&dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    git_in(&["init", "-q", "-b", "main"]);
    git_in(&["config", "user.name", "t"]);
    git_in(&["config", "user.email", "t@example.com"]);
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    git_in(&["add", "."]);
    git_in(&["commit", "-qm", "first"]);
    git_in(&["checkout", "-qb", "side"]);
    fs::write(dir.join("b.txt"), "b\n").unwrap();
    git_in(&["add", "."]);
    git_in(&["commit", "-qm", "add b"]);
    git_in(&["checkout", "-q", "main"]);
    fs::write(dir.join("a.txt"), "two\n").unwrap();
    fs::write(dir.join("new.txt"), "n\n").unwrap();
    app.handle(Event::Git(git::snapshot(&dir, &[])));
    app.branch = Some("main".into());
    app.set_left(CHANGES);
    app.files_width = 0.3; // Room for every action, Compare last.

    press(&mut app, KeyCode::Char(' '), KeyModifiers::NONE);
    assert_eq!(app.picked, BTreeSet::from(["a.txt".to_owned()]));
    let screen = screen_text(&mut app);
    assert!(
        screen.contains("● a.txt") && screen.contains("1 of 2 chosen"),
        "{screen}"
    );
    press(&mut app, KeyCode::Char('a'), KeyModifiers::NONE);
    assert!(app.picked.is_empty(), "a clears a choice");
    press(&mut app, KeyCode::Char('a'), KeyModifiers::NONE);
    assert_eq!(app.picked.len(), 2, "then picks everything");
    press(&mut app, KeyCode::Char('p'), KeyModifiers::NONE);
    assert!(app.modal.is_none(), "nothing to cherry-pick here");

    let button = find_on_screen(&mut app, "b Compare");
    click(&mut app, button);
    let Some(Modal::Pick { items, .. }) = &app.modal else {
        panic!("expected the branches")
    };
    assert_eq!(items, &[UNCOMMITTED, "main", "side"]);
    type_text(&mut app, "side");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    let Some(Modal::Pick { items, .. }) = &app.modal else {
        panic!("expected the bases")
    };
    assert_eq!(items, &["main"]);
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    pump(&mut app, &rx, |app| app.compare.is_some());
    let screen = screen_text(&mut app);
    for text in [
        "side → main",
        "Commits 1 ─",
        "add b",
        "Files 1 ─",
        "b.txt",
        "p Cherry-pick",
    ] {
        assert!(screen.contains(text), "{text}: {screen}");
    }

    app.changes.selected = 3;
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(
        app.editor.docs[app.editor.active].title(),
        "b.txt main...side"
    );
    app.set_focus(Focus::Files);
    press(&mut app, KeyCode::Char('g'), KeyModifiers::NONE);
    let Some(Modal::Confirm { title, .. }) = &app.modal else {
        panic!("taking a file asks first")
    };
    assert!(title.contains("Make b.txt as on side?"), "{title}");
    press(&mut app, KeyCode::Char('n'), KeyModifiers::NONE);
    assert!(!dir.join("b.txt").exists(), "no means no");

    app.changes.selected = 1;
    press(&mut app, KeyCode::Char('p'), KeyModifiers::NONE);
    let Some(Modal::Confirm { title, .. }) = &app.modal else {
        panic!("cherry-picking asks first")
    };
    assert!(
        title.starts_with("Cherry-pick ") && title.ends_with(" onto main?"),
        "{title}"
    );
    press(&mut app, KeyCode::Char('y'), KeyModifiers::NONE);
    pump(&mut app, &rx, |app| app.modal.is_none());
    assert!(
        app.message
            .as_deref()
            .unwrap_or_default()
            .starts_with("Cherry-picked")
    );
    assert_eq!(git_in(&["log", "-1", "--format=%s"]), "add b\n");
    assert!(app.compare.is_some(), "still comparing, read again");

    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert!(
        app.compare.is_none(),
        "Esc goes back to the uncommitted changes"
    );
    let plan = changes::Plan {
        commits: vec![changes::Commit {
            message: "feat: add a new file".into(),
            files: vec!["new.txt".into()],
        }],
        left_out: vec!["a.txt".into()],
    };
    app.handle(Event::CommitPlan(Ok(plan)));
    assert_eq!(
        app.editor.docs[app.editor.active].title(),
        "commits to make"
    );
    assert!(
        matches!(&app.modal, Some(Modal::Confirm { title, .. }) if title == "Make this commit?")
    );
    press(&mut app, KeyCode::Char('y'), KeyModifiers::NONE);
    pump(&mut app, &rx, |app| app.modal.is_none());
    assert_eq!(app.message.as_deref(), Some("Made 1 commit."));
    assert_eq!(
        git_in(&["log", "-1", "--format=%B"]),
        "feat: add a new file\n\n"
    );
    assert_eq!(git_in(&["status", "--porcelain"]), " M a.txt\n");

    app.set_focus(Focus::Files);
    press(&mut app, KeyCode::Char('r'), KeyModifiers::NONE);
    assert_eq!(app.focus, Focus::Claude, "the review runs in a Claude tab");
    assert_eq!(
        (app.claude.tabs.len(), app.claude.active),
        (2, 1),
        "next to the tab the pane started with"
    );
}

#[test]
fn the_history_tab_finds_tags_resets_and_branches_once_confirmed() {
    let (mut app, dir) = app_in("historyactions");
    let (tx, rx) = mpsc::sync_channel(64);
    app.tx = tx;
    let git_in = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .current_dir(&dir)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    git_in(&["init", "-q", "-b", "main"]);
    git_in(&["config", "user.name", "t"]);
    git_in(&["config", "user.email", "t@example.com"]);
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    git_in(&["add", "."]);
    git_in(&["commit", "-qm", "first"]);
    git_in(&["checkout", "-qb", "side"]);
    git_in(&["commit", "-q", "--allow-empty", "-m", "on side"]);
    git_in(&["checkout", "-q", "main"]);
    fs::write(dir.join("a.txt"), "two\n").unwrap();
    git_in(&["commit", "-qam", "second"]);
    app.handle(Event::Git(git::snapshot(&dir, &[])));
    app.branch = Some("main".into());
    app.set_left(HISTORY);
    pump(&mut app, &rx, |app| !app.history_running);
    assert_eq!(app.history_commits.len(), 3);

    // As an agent would, from outside: HEAD stays put, a ref moves.
    git_in(&["tag", "outside"]);
    app.handle(Event::Git(git::snapshot(&dir, &[])));
    pump(&mut app, &rx, |app| {
        app.history_commits
            .iter()
            .any(|c| c.refs.contains(&Ref::Tag("outside".into())))
    });
    let selected = |app: &App| app.selected_commit().unwrap().clone();

    press(&mut app, KeyCode::Char('/'), KeyModifiers::NONE);
    type_text(&mut app, "ON SIDE");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    let side = selected(&app);
    assert_eq!(side.subject, "on side");
    press(&mut app, KeyCode::Char('y'), KeyModifiers::NONE);
    assert_eq!(app.clipboard, side.hash);
    press(&mut app, KeyCode::Char('c'), KeyModifiers::NONE);
    let Some(Modal::Pick { items, .. }) = &app.modal else {
        panic!("checking out asks where")
    };
    assert_eq!(
        items,
        &["side".to_owned(), format!("{} (detached)", side.short)]
    );
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);

    press(&mut app, KeyCode::Char('t'), KeyModifiers::NONE);
    type_text(&mut app, "v1");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    pump(&mut app, &rx, |app| {
        app.history_commits
            .iter()
            .any(|c| c.refs.contains(&Ref::Tag("v1".into())))
    });
    assert_eq!(
        git_in(&["rev-parse", "v1"]),
        side.hash,
        "the history reloads"
    );

    press(&mut app, KeyCode::Char('/'), KeyModifiers::NONE);
    type_text(&mut app, "first");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    let first = selected(&app);
    fs::write(dir.join("a.txt"), "edited\n").unwrap();
    press(&mut app, KeyCode::Char('x'), KeyModifiers::NONE);
    type_text(&mut app, "hard");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    let Some(Modal::Confirm { title, .. }) = &app.modal else {
        panic!("a hard reset asks again")
    };
    assert!(
        title.starts_with("Discard every uncommitted change and reset main"),
        "{title}"
    );
    press(&mut app, KeyCode::Char('n'), KeyModifiers::NONE);
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "edited\n");
    press(&mut app, KeyCode::Char('x'), KeyModifiers::NONE);
    type_text(&mut app, "soft");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    pump(&mut app, &rx, |app| app.modal.is_none());
    assert_eq!(git_in(&["rev-parse", "HEAD"]), first.hash);
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "edited\n");

    press(&mut app, KeyCode::Char('b'), KeyModifiers::NONE);
    type_text(&mut app, "feature");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    pump(&mut app, &rx, |app| app.modal.is_none());
    assert_eq!(git_in(&["branch", "--show-current"]), "feature");

    pump(&mut app, &rx, |app| !app.history_running);
    press(&mut app, KeyCode::Char('a'), KeyModifiers::NONE);
    pump(&mut app, &rx, |app| !app.history_running);
    assert_eq!(app.history_commits.len(), 1, "only the current branch");
    assert!(screen_text(&mut app).contains("Only "));
}

#[test]
fn changed_files_sort_into_sections_and_fit_their_width() {
    let root = Path::new("/r");
    let status: Vec<(String, PathBuf)> = [
        ("UU", "conflict.rs"),
        ("M ", "src/staged.rs"),
        ("MM", "src/both.rs"),
        ("??", "a/very/long/folder/name/new_file_with_a_long_name.rs"),
        (" D", "gone.rs"),
    ]
    .iter()
    .map(|(code, path)| (code.to_string(), root.join(path)))
    .collect();
    let counts = HashMap::from([(root.join("src/both.rs"), (12, 3))]);
    let picked = BTreeSet::from(["gone.rs".to_owned()]);
    let rows = change_rows(root, &status, &counts, &picked, 30);
    let text = |line: &Line| {
        line.spans
            .iter()
            .map(|s| s.content.as_ref())
            .collect::<String>()
    };
    let keys: Vec<&str> = rows.iter().map(|(_, key)| key.as_str()).collect();
    assert_eq!(
        keys,
        [
            "",
            "conflict.rs",
            "",
            "src/staged.rs",
            "",
            "src/both.rs",
            "a/very/long/folder/name/new_file_with_a_long_name.rs",
            "gone.rs"
        ]
    );
    for (line, _) in &rows {
        assert_eq!(line.width(), 30, "{:?}", text(line));
    }
    assert!(text(&rows[0].0).starts_with("Merge conflicts 1 ─"));
    assert!(text(&rows[1].0).ends_with(" !"));
    assert!(
        text(&rows[3].0).ends_with(" M"),
        "staged shows its staged letter"
    );
    assert!(text(&rows[5].0).starts_with("○ both.rs src"));
    assert!(text(&rows[5].0).ends_with("+12 -3 M"));
    assert!(
        text(&rows[6].0).starts_with("○ new_file_with_a_lo"),
        "names cut last"
    );
    assert!(text(&rows[6].0).contains("…") && text(&rows[6].0).ends_with(" U"));
    assert!(text(&rows[7].0).starts_with("● gone.rs") && text(&rows[7].0).ends_with(" D"));

    for (age, short) in [
        ("5 seconds ago", "5s"),
        ("3 hours ago", "3h"),
        ("1 year, 2 months ago", "1y"),
        ("4 months ago", "4mo"),
        ("now", "now"),
    ] {
        assert_eq!(files::short_age(age), short);
    }
}

#[test]
fn changes_and_history_tabs_open_read_only_diffs() {
    let (mut app, dir) = app_in("gittabs");
    let run = |args: &[&str]| {
        let status = std::process::Command::new("git")
            .current_dir(&dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    };
    run(&["init", "-q"]);
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    run(&["add", "."]);
    run(&["commit", "-qm", "first commit"]);
    fs::write(dir.join("a.txt"), "two\n").unwrap();
    fs::write(dir.join("new.txt"), "brand new\n").unwrap();
    app.handle(Event::Git(git::snapshot(&dir, &[])));

    press(&mut app, KeyCode::Tab, KeyModifiers::NONE);
    assert_eq!(app.left, CHANGES, "Tab switches the Explorer's tabs");
    press(&mut app, KeyCode::BackTab, KeyModifiers::SHIFT);
    assert_eq!(app.left, 0);
    press(&mut app, KeyCode::PageDown, KeyModifiers::ALT);
    assert_eq!(app.left, CHANGES);
    press(&mut app, KeyCode::Right, KeyModifiers::SHIFT);
    assert_eq!(app.left, HISTORY, "so do Shift+←/→");
    press(&mut app, KeyCode::Left, KeyModifiers::SHIFT);
    assert_eq!(app.left, CHANGES);
    let screen = screen_text(&mut app);
    for text in [
        "2 changed",
        "Changes 2 ─",
        "○ a.txt",
        "+1 -1 M",
        "○ new.txt",
    ] {
        assert!(screen.contains(text), "{text}: {screen}");
    }
    assert_eq!(
        app.changes.selected, 1,
        "a section's title can't be selected"
    );

    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app.focus, Focus::Editor);
    let diff = |app: &App| app.editor.docs[app.editor.active].buf.text();
    assert_eq!(app.editor.docs[app.editor.active].title(), "a.txt diff");
    assert!(diff(&app).contains("-one\n+two"), "{}", diff(&app));
    let before = diff(&app);
    type_text(&mut app, "x");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    press(&mut app, KeyCode::Char('s'), KeyModifiers::CONTROL);
    assert!(app.modal.is_none(), "a diff can't be saved");
    assert_eq!(diff(&app), before, "or typed into");

    app.set_focus(Focus::Files);
    press(&mut app, KeyCode::Down, KeyModifiers::NONE);
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(
        app.editor.docs[app.editor.active].buf.text(),
        "brand new\n",
        "a new file has no diff, so it opens"
    );

    app.set_focus(Focus::Files);
    press(&mut app, KeyCode::PageDown, KeyModifiers::ALT);
    assert_eq!(app.left, HISTORY);
    assert!(app.history_running, "opening the tab reads the history");
    app.handle(Event::History(git::history(&dir, true, HISTORY_PAGE)));
    press(&mut app, KeyCode::Char('z'), KeyModifiers::ALT);
    let screen = screen_text(&mut app);
    press(&mut app, KeyCode::Char('z'), KeyModifiers::ALT);
    assert!(screen.contains("◉ "), "{screen}");
    assert!(screen.contains("(HEAD -> "), "{screen}");
    assert!(screen.contains("first commit  t, "), "{screen}");
    assert!(
        screen.contains("t <t@example.com>"),
        "the details: {screen}"
    );

    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app.focus, Focus::Editor);
    assert!(diff(&app).contains("first commit") && diff(&app).contains("+one"));
    let views = app
        .editor
        .docs
        .iter()
        .filter(|doc| doc.path.is_none())
        .count();
    assert_eq!(views, 1, "the commit replaced the diff in the same tab");

    app.set_focus(Focus::Files);
    press(&mut app, KeyCode::PageDown, KeyModifiers::ALT);
    assert_eq!(app.left, 0, "tabs wrap around");
}

fn server_rig(name: &str) -> (App, PathBuf, std::sync::mpsc::Receiver<Event>, PathBuf) {
    let (mut app, dir) = app_in(name);
    let (tx, rx) = mpsc::sync_channel(256);
    app.servers = Servers::with_config(dir.clone(), tx, dir.join("config.json"));
    let log = dir.join("server.log");
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mock_lsp.py");
    let command = format!("MOCK_LSP_LOG='{}' exec python3 '{script}'", log.display());
    app.servers.command_override = Some(vec!["sh".to_owned(), "-c".to_owned(), command]);
    (app, dir, rx, log)
}

/// Handles worker messages until `done` says so.
fn pump(app: &mut App, rx: &std::sync::mpsc::Receiver<Event>, done: impl Fn(&App) -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        if done(app) {
            return;
        }
        if let Ok(event) = rx.recv_timeout(std::time::Duration::from_millis(50)) {
            app.handle(event);
        }
    }
    panic!("timed out waiting; message: {:?}", app.message);
}

fn logged_methods(log: &std::path::Path) -> Vec<String> {
    fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter_map(|entry| entry["method"].as_str().map(str::to_owned))
        .collect()
}

/// A column in a line with a character outside the BMP, where bytes, chars and UTF-16 all differ.
const CODE: &str = "fn target() {}\nfn main() { let s = \"😀\"; target(); }\nBAD line\n";

fn open_code(app: &mut App, dir: &std::path::Path) -> PathBuf {
    let path = dir.join("code.rs");
    fs::write(&path, CODE).unwrap();
    app.open_file(&path);
    path
}

fn cursor_on_call(app: &mut App) {
    let line = CODE.lines().nth(1).unwrap();
    let col = line.find("target();").unwrap();
    app.editor
        .doc()
        .unwrap()
        .buf
        .set_cursor(crate::panes::editor::Pos { line: 1, col }, false);
}

#[test]
fn language_servers_never_start_until_the_user_says_so_and_it_is_remembered() {
    let (mut app, dir, rx, log) = server_rig("trust");
    open_code(&mut app, &dir);
    for _ in 0..3 {
        app.handle(Event::Tick);
    }
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(
        !log.exists(),
        "nothing may start just because a file is open"
    );

    press(&mut app, KeyCode::F(12), KeyModifiers::NONE);
    let Some(Modal::Confirm { title, .. }) = &app.modal else {
        panic!("expected a question")
    };
    assert!(
        title.contains("rust-analyzer") && title.contains("run code"),
        "{title}"
    );
    press(&mut app, KeyCode::Char('n'), KeyModifiers::NONE);
    app.handle(Event::Tick);
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(!log.exists(), "n means no");
    assert!(!app.servers.trusts("rust-analyzer"));

    press(&mut app, KeyCode::F(8), KeyModifiers::NONE);
    press(&mut app, KeyCode::Char('y'), KeyModifiers::NONE);
    assert!(app.servers.is_running(0));
    assert!(app.servers.trusts("rust-analyzer"));
    assert!(
        fs::read_to_string(dir.join("config.json"))
            .unwrap()
            .contains(dir.to_str().unwrap()),
        "saved for this project"
    );

    // Another run in this project starts it without asking; another project still asks.
    let (tx, _rx2) = mpsc::sync_channel(8);
    let again = Servers::with_config(dir.clone(), tx.clone(), dir.join("config.json"));
    assert!(again.trusts("rust-analyzer"));
    let elsewhere = Servers::with_config(
        PathBuf::from("/some/other/project"),
        tx,
        dir.join("config.json"),
    );
    assert!(!elsewhere.trusts("rust-analyzer"));
    drop(rx);
}

#[test]
fn a_trusted_server_starts_by_itself_and_reports_problems_and_saves() {
    let (mut app, dir, rx, log) = server_rig("diagnostics");
    app.servers.trust("rust-analyzer").unwrap();
    let path = open_code(&mut app, &dir);
    app.handle(Event::Tick);
    assert!(app.servers.is_running(0));
    pump(&mut app, &rx, |app| {
        app.editor
            .diagnostics
            .get(&path)
            .is_some_and(|list| !list.is_empty())
    });

    let problems = &app.editor.diagnostics[&path];
    assert_eq!((problems[0].line, problems[0].severity), (2, 1));
    assert_eq!(
        problems[0].message, "mock problem: BAD",
        "only the first line of a message"
    );

    let mut terminal = Terminal::new(TestBackend::new(150, 30)).unwrap();
    terminal.draw(|frame| app.draw(frame)).unwrap();
    let text: String = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect();
    assert!(
        text.contains("BAD line   mock problem: BAD"),
        "shown at the end of the line"
    );

    press(&mut app, KeyCode::F(8), KeyModifiers::NONE);
    assert_eq!(
        app.editor.doc().unwrap().buf.cursor.line,
        2,
        "F8 jumps to it"
    );
    assert_eq!(app.message.as_deref(), Some("1 problem: mock problem: BAD"));

    // Edits reach the server. Fixing the line clears the problem.
    let doc = app.editor.doc().unwrap();
    doc.buf.replace_all("fn target() {}\nfine\n");
    app.handle(Event::Tick);
    pump(&mut app, &rx, |app| {
        app.editor.diagnostics[&path].is_empty()
    });

    // Saves reach the server, which is when rust-analyzer runs cargo check.
    press(&mut app, KeyCode::Char('s'), KeyModifiers::CONTROL);
    app.handle(Event::Tick);
    pump(&mut app, &rx, |app| {
        app.editor.diagnostics[&path]
            .iter()
            .any(|problem| problem.message == "mock saw the save")
    });

    // Closing the tab tells the server too, and the server sends the whole file on change.
    press(&mut app, KeyCode::Char('w'), KeyModifiers::ALT);
    app.handle(Event::Tick);
    pump(&mut app, &rx, |_| {
        logged_methods(&log).contains(&"textDocument/didClose".to_owned())
    });
    let methods = logged_methods(&log);
    assert_eq!(methods[0], "initialize", "the handshake comes first");
    assert_eq!(methods[1], "initialized");
    let reply = fs::read_to_string(&log).unwrap();
    assert!(
        reply
            .lines()
            .any(|line| line.contains("\"id\":900") || line.contains("\"id\": 900")),
        "the server's own request got an answer"
    );
}

#[test]
fn go_to_definition_converts_columns_and_shift_f12_comes_back() {
    let (mut app, dir, rx, _log) = server_rig("definition");
    let path = open_code(&mut app, &dir);
    cursor_on_call(&mut app);
    press(&mut app, KeyCode::F(12), KeyModifiers::NONE);
    press(&mut app, KeyCode::Char('y'), KeyModifiers::NONE);
    pump(&mut app, &rx, |app| app.editor.docs[0].buf.cursor.line == 0);
    let cursor = app.editor.docs[0].buf.cursor;
    assert_eq!(cursor.col, 3, "on the name of `fn target`");
    assert_eq!(app.message, None);

    press(&mut app, KeyCode::F(12), KeyModifiers::SHIFT);
    let back = app.editor.docs[0].buf.cursor;
    assert_eq!(
        (back.line, back.col),
        (1, CODE.lines().nth(1).unwrap().find("target();").unwrap()),
        "back where it started"
    );
    press(&mut app, KeyCode::F(12), KeyModifiers::SHIFT);
    assert_eq!(app.message.as_deref(), Some("Nowhere to go back to."));

    // A word with no definition, and a jump into another file.
    app.editor
        .doc()
        .unwrap()
        .buf
        .set_cursor(crate::panes::editor::Pos { line: 2, col: 0 }, false);
    press(&mut app, KeyCode::F(12), KeyModifiers::NONE);
    pump(&mut app, &rx, |app| {
        app.message.as_deref() == Some("No definition found.")
    });

    let other = dir.join("other.rs");
    fs::write(&other, "// a comment first\nfn elsewhere() {}\n").unwrap();
    app.open_file(&other);
    app.handle(Event::Tick);
    app.open_file(&path);
    let doc = app.editor.doc().unwrap();
    doc.buf.replace_all("elsewhere();\n");
    doc.buf
        .set_cursor(crate::panes::editor::Pos { line: 0, col: 0 }, false);
    press(&mut app, KeyCode::F(12), KeyModifiers::NONE);
    pump(&mut app, &rx, |app| {
        app.editor.docs[app.editor.active].path.as_deref() == Some(other.as_path())
    });
    assert_eq!(app.editor.docs[app.editor.active].buf.cursor.line, 1);
    press(&mut app, KeyCode::F(12), KeyModifiers::SHIFT);
    assert_eq!(
        app.editor.docs[app.editor.active].path.as_deref(),
        Some(path.as_path()),
        "back across files"
    );
}

#[test]
fn no_definition_says_when_the_server_is_still_loading() {
    let (mut app, dir, rx, _log) = server_rig("loading");
    app.servers.trust("rust-analyzer").unwrap();
    let path = dir.join("code.rs");
    fs::write(&path, "STILL_LOADING\nunknown_word\n").unwrap();
    app.open_file(&path);
    app.handle(Event::Tick);
    // A problem-free first report means the server has seen the file and reported its work.
    pump(&mut app, &rx, |app| {
        app.editor.diagnostics.contains_key(&path)
    });
    let doc = app.editor.doc().unwrap();
    doc.buf
        .set_cursor(crate::panes::editor::Pos { line: 1, col: 0 }, false);
    press(&mut app, KeyCode::F(12), KeyModifiers::NONE);
    pump(&mut app, &rx, |app| {
        app.message
            .as_deref()
            .is_some_and(|text| text.starts_with("Nothing found yet"))
    });
    assert_eq!(
        app.message.as_deref(),
        Some("Nothing found yet, but rust-analyzer is still working (Indexing). Try again soon.")
    );

    // The server finishes, and now "nothing" means nothing.
    let doc = app.editor.doc().unwrap();
    doc.buf.replace_all("done\nunknown_word\n");
    doc.buf
        .set_cursor(crate::panes::editor::Pos { line: 1, col: 0 }, false);
    press(&mut app, KeyCode::F(12), KeyModifiers::NONE);
    pump(&mut app, &rx, |app| {
        app.message.as_deref() == Some("No definition found.")
    });
}

#[test]
fn a_late_definition_answer_does_not_pull_the_user_away() {
    let (mut app, dir, rx, _log) = server_rig("late");
    app.servers.trust("rust-analyzer").unwrap();
    open_code(&mut app, &dir);
    app.handle(Event::Tick);
    let asked = |app: &mut App| {
        cursor_on_call(app);
        press(app, KeyCode::F(12), KeyModifiers::NONE);
        assert!(app.message.is_some());
    };

    // Moved to another pane: keystrokes must stay there.
    asked(&mut app);
    app.set_focus(Focus::Claude);
    pump(&mut app, &rx, |app| app.message.is_none());
    assert_eq!(app.focus, Focus::Claude);
    assert_eq!(app.editor.docs[0].buf.cursor.line, 1, "no jump");
    app.set_focus(Focus::Editor);

    // Moved the cursor.
    asked(&mut app);
    press(&mut app, KeyCode::Down, KeyModifiers::NONE);
    app.message = Some("waiting".to_owned());
    pump(&mut app, &rx, |app| app.message.is_none());
    assert_eq!(app.editor.docs[0].buf.cursor.line, 2, "no jump");

    // Kept typing.
    asked(&mut app);
    type_text(&mut app, "x");
    app.message = Some("waiting".to_owned());
    pump(&mut app, &rx, |app| app.message.is_none());
    assert_eq!(app.editor.docs[0].buf.cursor.line, 1, "no jump");

    // Stayed put: it jumps.
    app.editor.doc().unwrap().buf.undo();
    asked(&mut app);
    pump(&mut app, &rx, |app| app.editor.docs[0].buf.cursor.line == 0);
}

#[test]
fn a_server_that_cannot_launch_reports_it_once() {
    let (mut app, dir, rx, _log) = server_rig("nolaunch");
    app.servers.command_override = Some(vec!["/nonexistent/server".to_owned()]);
    app.servers.trust("rust-analyzer").unwrap();
    open_code(&mut app, &dir);
    app.handle(Event::Tick);
    assert!(
        app.message
            .as_deref()
            .unwrap()
            .starts_with("Can't start rust-analyzer")
    );
    app.message = None;
    app.handle(Event::Tick);
    assert_eq!(app.message, None, "not repeated every second");
    assert!(app.servers.has_failed(0));
    drop(rx);
}

#[test]
fn a_server_that_dies_explains_why_and_does_not_restart_in_a_loop() {
    let (mut app, dir, rx, _log) = server_rig("crash");
    // Like rustup's placeholder for a component that isn't installed.
    let command =
        "echo \"error: Unknown binary 'rust-analyzer' in official toolchain\" >&2; exit 1";
    app.servers.command_override = Some(vec!["sh".to_owned(), "-c".to_owned(), command.to_owned()]);
    app.servers.trust("rust-analyzer").unwrap();
    open_code(&mut app, &dir);
    app.handle(Event::Tick);
    pump(&mut app, &rx, |app| !app.servers.is_running(0));
    assert_eq!(
        app.message.as_deref(),
        Some("rust-analyzer stopped: error: Unknown binary 'rust-analyzer' in official toolchain")
    );

    app.handle(Event::Tick);
    assert!(!app.servers.is_running(0), "no restart loop");
    assert!(app.servers.has_failed(0));

    press(&mut app, KeyCode::F(12), KeyModifiers::NONE);
    assert!(app.modal.is_some(), "asking explicitly can try again");
}

#[test]
fn language_servers_do_not_get_api_keys_and_die_with_the_app() {
    let (mut app, dir, rx, log) = server_rig("secrets");
    // SAFETY: tests only read this variable in child processes.
    unsafe { std::env::set_var("OPENROUTER_API_KEY", "sk-should-not-leak") };
    app.servers.trust("rust-analyzer").unwrap();
    open_code(&mut app, &dir);
    app.handle(Event::Tick);
    pump(&mut app, &rx, |_| {
        log.exists() && logged_methods(&log).len() >= 2
    });
    let first: serde_json::Value =
        serde_json::from_str(fs::read_to_string(&log).unwrap().lines().next().unwrap()).unwrap();
    assert_eq!(first["secret"], serde_json::Value::Null);
    let pid = first["pid"].as_i64().unwrap();
    drop(app);
    let alive = std::path::Path::new("/proc").join(pid.to_string()).exists();
    assert!(!alive, "the server must not outlive the app");
}

#[test]
fn files_with_no_server_explain_what_to_install() {
    let (mut app, dir) = app_in("noserver");
    fs::write(dir.join("notes.txt"), "text").unwrap();
    app.open_file(&dir.join("notes.txt"));
    press(&mut app, KeyCode::F(12), KeyModifiers::NONE);
    assert_eq!(
        app.message.as_deref(),
        Some("No language server is known for this kind of file.")
    );
    assert!(app.modal.is_none());
}

#[test]
fn fuzzy_matching_ranks_what_you_probably_meant_first() {
    let items: Vec<String> = [
        "tests/app_helpers/mod.rs",
        "src/chat.rs",
        "src/app.rs",
        "docs/a/p/p.md",
        "README.md",
    ]
    .map(String::from)
    .to_vec();
    let top = |query: &str| {
        rank(&items, query)
            .first()
            .map(|&index| items[index].as_str())
    };
    assert_eq!(
        top("app"),
        Some("src/app.rs"),
        "the file name beats a folder name"
    );
    assert_eq!(top("chat"), Some("src/chat.rs"));
    assert_eq!(top("CHAT"), Some("src/chat.rs"), "case doesn't matter");
    assert_eq!(top("schr"), Some("src/chat.rs"), "letters may have gaps");
    assert_eq!(top("zzz"), None);
    assert_eq!(
        rank(&items, ""),
        [0, 1, 2, 3, 4],
        "no filter keeps the original order"
    );
    assert_eq!(fuzzy_score("abc", "cba"), None, "order matters");
}

#[test]
fn ctrl_p_finds_a_file_and_stays_out_of_claudes_way() {
    let (mut app, dir) = app_in("ctrlp");
    fs::create_dir_all(dir.join("src/deep")).unwrap();
    fs::write(dir.join("src/deep/needle.rs"), "found it").unwrap();
    fs::write(dir.join(".gitignore"), "skipped.txt\n").unwrap();
    fs::write(dir.join("skipped.txt"), "").unwrap();
    app.files.refresh();

    app.set_focus(Focus::Claude);
    press(&mut app, KeyCode::Char('p'), KeyModifiers::CONTROL);
    assert!(app.modal.is_none(), "Claude Code uses Ctrl+P");

    app.set_focus(Focus::Files);
    press(&mut app, KeyCode::Char('p'), KeyModifiers::CONTROL);
    let Some(Modal::Pick { items, .. }) = &app.modal else {
        panic!("expected the picker")
    };
    assert!(!items.iter().any(|item| item == "skipped.txt"));
    type_text(&mut app, "ndl");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app.focus, Focus::Editor);
    assert_eq!(app.editor.docs[0].buf.text(), "found it");
    assert_eq!(
        app.files.rows[app.files.selected].name, "needle.rs",
        "the tree reveals it"
    );
}

#[test]
fn selections_read_like_text_and_cope_with_wide_characters() {
    let area = Rect::new(0, 0, 12, 4);
    let mut buffer = ScreenBuffer::empty(area);
    buffer.set_string(0, 0, "first line", Style::new());
    buffer.set_string(0, 1, "日本語 wide", Style::new());
    buffer.set_string(0, 2, "third", Style::new());
    let rect = Rect::new(0, 0, 12, 3);
    assert_eq!(
        read_selection(&mut buffer, rect, (6, 0), (4, 2)),
        "line\n日本語 wide\nthird"
    );
    assert_eq!(
        read_selection(&mut buffer, rect, (4, 2), (6, 0)),
        "line\n日本語 wide\nthird",
        "dragging backwards"
    );
    assert_eq!(read_selection(&mut buffer, rect, (0, 1), (5, 1)), "日本語");
    assert_eq!(
        read_selection(&mut buffer, rect, (0, 0), (99, 99)),
        "first line\n日本語 wide\nthird",
        "clamped to the pane"
    );
    assert!(buffer[(6, 0)].modifier.contains(SELECTED));
}

#[test]
fn dragging_a_border_between_panes_resizes_them() {
    let mouse = |app: &mut App, kind, column| {
        app.handle(Event::Input(TermEvent::Mouse(MouseEvent {
            kind,
            column,
            row: 10,
            modifiers: KeyModifiers::NONE,
        })));
        screen_text(app);
    };
    let down = MouseEventKind::Down(MouseButton::Left);
    let drag = MouseEventKind::Drag(MouseButton::Left);
    let up = MouseEventKind::Up(MouseButton::Left);
    let (mut app, dir) = app_in("resize");
    let (tx, _rx) = mpsc::sync_channel(8);
    app.servers = Servers::with_config(dir.clone(), tx, dir.join("config.json"));
    screen_text(&mut app);
    let editor = app.areas.editor;

    // Grabbing the Explorer's own border doesn't move it by a column.
    mouse(&mut app, down, editor.x - 1);
    mouse(&mut app, drag, editor.x - 1);
    assert_eq!(app.areas.editor, editor);
    mouse(&mut app, drag, 40);
    assert_eq!(
        app.areas.files.right() - 1,
        40,
        "the grabbed border follows"
    );
    mouse(&mut app, up, 40);
    mouse(&mut app, drag, 60);
    assert_eq!(app.areas.files.right() - 1, 40, "letting go ends the drag");

    let claude = app.areas.claude;
    mouse(&mut app, down, claude.x);
    mouse(&mut app, drag, 0);
    assert_eq!(
        app.areas.editor.width, MIN_PANE_WIDTH,
        "Claude can't squeeze the editor away"
    );
    mouse(&mut app, drag, 139);
    assert_eq!(app.areas.claude.width, MIN_PANE_WIDTH);
    mouse(&mut app, up, 139);
    assert!(app.selection.is_none(), "the drag didn't select text");
    assert_eq!(app.focus, Focus::Files, "nor focus a pane");

    app.handle(Event::Tick);
    let saved = fs::read_to_string(dir.join("config.json")).unwrap();
    let saved = saved_widths(&serde_json::from_str(&saved).unwrap());
    assert_eq!(saved, (app.files_width, app.claude_width));
    assert_eq!(saved_widths(&json!({"panes": {"files": 7}})), (0.18, 0.4));
}

#[test]
fn alt_shift_arrows_move_the_focused_panes_border() {
    let mut app = test_app();
    screen_text(&mut app);
    let (files, claude) = (app.areas.files.width, app.areas.claude.x);
    let mut press_and_draw = |pane, code| {
        app.focus = pane;
        press(&mut app, code, KeyModifiers::ALT | KeyModifiers::SHIFT);
        screen_text(&mut app);
        (app.areas.files.width, app.areas.claude.x)
    };
    assert_eq!(
        press_and_draw(Focus::Files, KeyCode::Right),
        (files + 2, claude)
    );
    assert_eq!(
        press_and_draw(Focus::Editor, KeyCode::Left),
        (files, claude)
    );
    assert_eq!(
        press_and_draw(Focus::Editor, KeyCode::Right),
        (files, claude + 2)
    );
    assert_eq!(
        press_and_draw(Focus::Claude, KeyCode::Left),
        (files, claude)
    );
}

#[test]
fn dragging_in_the_claude_pane_copies_but_a_plain_click_does_not() {
    let mouse = |kind, column, row| {
        Event::Input(TermEvent::Mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }))
    };
    let down = MouseEventKind::Down(MouseButton::Left);
    let drag = MouseEventKind::Drag(MouseButton::Left);
    let up = MouseEventKind::Up(MouseButton::Left);

    let mut app = test_app();
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
    terminal.draw(|frame| app.draw(frame)).unwrap();
    app.claude.close_tab();
    terminal.draw(|frame| app.draw(frame)).unwrap();
    let first = app.starts[TERMINAL_START].at(1);
    let (x, y) = (first.x, first.y - 1); // The start page's heading, "Start".

    app.handle(mouse(down, x, y));
    app.handle(mouse(up, x, y));
    terminal.draw(|frame| app.draw(frame)).unwrap();
    assert_eq!(app.clipboard, "", "a click isn't a selection");

    app.handle(mouse(down, x, y));
    app.handle(mouse(drag, x + 4, y));
    app.handle(mouse(up, x + 4, y));
    assert_eq!(app.clipboard, "", "copied on the next draw");
    terminal.draw(|frame| app.draw(frame)).unwrap();
    assert_eq!(app.clipboard, "Start");
    assert_eq!(app.message.as_deref(), Some("Copied 5 characters."));
    terminal.draw(|frame| app.draw(frame)).unwrap();
    assert_eq!(
        app.message.as_deref(),
        Some("Copied 5 characters."),
        "copies once"
    );

    app.handle(Event::Input(TermEvent::Key(KeyEvent::new(
        KeyCode::Char('x'),
        KeyModifiers::NONE,
    ))));
    assert!(app.selection.is_none(), "a key press clears the highlight");

    // Ctrl+C over a highlight copies it again instead of interrupting, and puts it away.
    app.handle(mouse(down, x, y));
    app.handle(mouse(drag, x + 1, y));
    app.handle(mouse(up, x + 1, y));
    terminal.draw(|frame| app.draw(frame)).unwrap();
    app.clipboard.clear();
    let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    app.handle(Event::Input(TermEvent::Key(ctrl_c)));
    assert_eq!(app.clipboard, "St");
    assert_eq!(app.message.as_deref(), Some("Copied 2 characters."));
    assert!(app.selection.is_none());
}

/// Every pane has content, and a popup is open, at every small terminal size.
#[test]
fn drawing_never_panics_at_any_terminal_size() {
    let (mut app, dir) = app_in("sizes");
    fs::write(dir.join("a.txt"), "日本語\n\tindented\n".repeat(50)).unwrap();
    app.files.refresh();
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);

    let draw_all = |app: &mut App| {
        for width in 1..50 {
            for height in 1..16 {
                let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
                terminal.draw(|frame| app.draw(frame)).unwrap();
            }
        }
    };
    draw_all(&mut app);
    let status = vec![(" M".to_owned(), dir.join("a.txt"))];
    app.handle(Event::Git(Some(git::Snapshot {
        head: None,
        refs: String::new(),
        changes: Default::default(),
        bases: Vec::new(),
        status,
        counts: Default::default(),
    })));
    let commit = git::LogLine {
        hash: "abc1234".to_owned(),
        subject: "日本語 subject".to_owned(),
        date: "now".to_owned(),
    };
    let commits = (0..30).map(|i| git::Commit {
        hash: format!("{i:040x}"),
        short: format!("{i:07x}"),
        parents: vec![format!("{:040x}", i + 1), format!("{:040x}", i + 7)],
        refs: vec![Ref::Head(Some("日本語".into())), Ref::Tag("v1".into())],
        subject: "日本語 subject".to_owned(),
        body: "日本語 ".repeat(40),
        ..git::Commit::default()
    });
    app.handle(Event::History(Some(commits.collect())));
    for tab in [CHANGES, HISTORY, 0] {
        app.left = tab;
        draw_all(&mut app);
    }
    app.repo = true;
    app.compare = Some(git::Comparison {
        base: "main".to_owned(),
        head: "日本語-branch".to_owned(),
        commits: vec![commit.clone(); 5],
        files: vec![("M".to_owned(), "a.txt".to_owned())],
        counts: Default::default(),
    });
    app.left = CHANGES;
    app.claude.new_menu();
    draw_all(&mut app);
    app.compare = None;
    app.left = 0;
    for pane in ['1', '2', '3'] {
        press(&mut app, KeyCode::Char(pane), KeyModifiers::ALT);
        press(&mut app, KeyCode::Char('z'), KeyModifiers::ALT);
        let mut terminal = Terminal::new(TestBackend::new(3, 3)).unwrap();
        terminal.draw(|frame| app.draw(frame)).unwrap();
        press(&mut app, KeyCode::Char('z'), KeyModifiers::ALT);
    }
    app.set_focus(Focus::Files);
    type_text(&mut app, "n");
    draw_all(&mut app);
    app.modal = Some(Modal::pick(
        "Pick",
        vec!["a very long item ".repeat(20); 40],
        Then::OpenFile,
    ));
    draw_all(&mut app);
    app.modal = Some(Modal::Confirm {
        title: "A long question ".repeat(20),
        then: Then::Quit,
    });
    draw_all(&mut app);
    for kind in [
        Popover::Keys,
        Popover::Claude,
        Popover::Skills,
        Popover::Git,
        Popover::Layout,
        Popover::Theme,
        Popover::Stats,
        Popover::Kalipso,
    ] {
        app.modal = None;
        screen_text(&mut app); // Leaves the footer of a bigger screen to anchor to.
        app.open_popover(kind);
        draw_all(&mut app);
    }
}

#[test]
fn click_focuses_the_pane_under_the_mouse() {
    let mut app = test_app();
    app.areas = Areas::compute(Rect::new(0, 0, 100, 30), None, 0.18, 0.4);
    let claude = app.areas.claude;
    app.handle(Event::Input(TermEvent::Mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: claude.x + 1,
        row: claude.y + 1,
        modifiers: KeyModifiers::NONE,
    })));
    assert_eq!(app.focus, Focus::Claude);
}

#[test]
fn a_right_click_opens_the_files_menu_whose_rows_act_on_that_row() {
    let (mut app, dir) = app_in("file-menu");
    fs::write(dir.join("old.txt"), "").unwrap();
    app.files.refresh();
    let at = find_on_screen(&mut app, "old.txt");
    mouse(&mut app, MouseEventKind::Down(MouseButton::Right), at);
    assert_eq!(popover_open(&app), Some(Popover::Files));
    let by_click = Some(Rect::new(at.0, at.1, 1, 1));
    assert!(matches!(&app.modal, Some(Modal::Pick { anchor, .. }) if *anchor == by_click));
    let menu = screen_text(&mut app);
    // A row's label, as its menu shows it. Its keys are a keycap at the end of its row.
    let row = |name| {
        let row = file_menu_row(commands::named(name).unwrap());
        commands::split_row(&row).unwrap().0.to_owned()
    };
    let trash = (screen_rows(&mut app).into_iter())
        .find(|line| line.contains(&row("Files: move to the Trash")));
    assert!(trash.is_some_and(|line| line.contains(" Delete ")));
    assert!(menu.contains("old.txt"));
    type_text(&mut app, "rename");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(matches!(&app.modal, Some(Modal::Input { title, .. }) if title == "Rename old.txt to"));
    type_text(&mut app, "new.txt");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(dir.join("new.txt").is_file() && !dir.join("old.txt").exists());

    mouse(
        &mut app,
        MouseEventKind::Down(MouseButton::Right),
        (at.0, at.1 + 4),
    );
    let menu = screen_text(&mut app);
    assert!(
        menu.contains(&row("Files: new file")) && !menu.contains(&row("Files: rename")),
        "below the rows, the menu is for the project root"
    );
    let file = find_on_screen(&mut app, "new.txt");
    mouse(&mut app, MouseEventKind::Down(MouseButton::Right), file);
    assert!(
        screen_text(&mut app).contains(&row("Files: rename")),
        "a right-click outside the menu opens one there"
    );
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert!(app.modal.is_none());
}

#[test]
fn copy_cut_paste_and_duplicate_and_open_files_follow_a_move() {
    let (mut app, dir, events) = app_with_events("file-clipboard");
    fs::create_dir(dir.join("sub")).unwrap();
    fs::write(dir.join("a.txt"), "a").unwrap();
    app.files.refresh();
    let ctrl = |app: &mut App, c| press(app, KeyCode::Char(c), KeyModifiers::CONTROL);

    // A click opens the file and leaves the focus in the Explorer, for Ctrl+C to copy the file.
    let a = find_on_screen(&mut app, "a.txt");
    click(&mut app, a);
    assert_eq!(app.editor.docs[0].path, Some(dir.join("a.txt")));
    assert_eq!(app.focus, Focus::Files);
    ctrl(&mut app, 'c');
    ctrl(&mut app, 'v');
    wait_for_copy(&mut app, &events);
    assert_eq!(fs::read_to_string(dir.join("a copy.txt")).unwrap(), "a");
    assert_eq!(
        app.files.rows[app.files.selected].name, "a copy.txt",
        "the tree shows the copy"
    );

    app.files.reveal(&dir.join("a.txt"));
    ctrl(&mut app, 'x');
    press(&mut app, KeyCode::Home, KeyModifiers::NONE);
    ctrl(&mut app, 'v');
    assert!(dir.join("sub/a.txt").is_file() && !dir.join("a.txt").exists());
    assert_eq!(
        app.editor.docs[0].path.as_deref(),
        Some(dir.join("sub/a.txt").as_path())
    );
    assert!(app.files.clip.is_empty(), "what was cut is pasted once");

    type_text(&mut app, "D");
    wait_for_copy(&mut app, &events);
    assert!(dir.join("sub/a copy.txt").is_file());
}

#[test]
fn dragging_a_file_onto_a_folder_asks_then_moves_it() {
    let (mut app, dir) = app_in("file-drag");
    fs::create_dir(dir.join("sub")).unwrap();
    fs::write(dir.join("a.txt"), "").unwrap();
    app.files.refresh();
    let file = find_on_screen(&mut app, "a.txt");
    let folder = find_on_screen(&mut app, "sub");
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), file);
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), folder);
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), folder);
    assert!(
        matches!(&app.modal, Some(Modal::Confirm { title, .. }) if title == "Move a.txt into sub/?")
    );
    type_text(&mut app, "y");
    assert!(dir.join("sub/a.txt").is_file() && !dir.join("a.txt").exists());
}

#[test]
fn the_files_tab_has_buttons_and_a_click_below_the_rows_makes_new_files_at_the_root() {
    let (mut app, dir) = app_in("file-buttons");
    fs::create_dir(dir.join("sub")).unwrap();
    fs::write(dir.join("sub/inner.txt"), "").unwrap();
    app.files.reveal(&dir.join("sub/inner.txt"));
    let button = find_on_screen(&mut app, " File ");
    click(&mut app, button);
    assert!(matches!(&app.modal, Some(Modal::Input { title, .. }) if title == "New file in sub/"));
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);

    let inner = find_on_screen(&mut app, "inner.txt");
    click(&mut app, (inner.0, inner.1 + 3));
    type_text(&mut app, "n");
    type_text(&mut app, "top.txt");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(dir.join("top.txt").is_file());

    // Refresh shows what another program made, without waiting for the once-a-second check.
    app.files_width = 0.5; // Room for every button.
    screen_text(&mut app); // Settles the reveal of top.txt, which rebuilds the tree.
    fs::write(dir.join("agent.txt"), "").unwrap();
    assert!(!screen_text(&mut app).contains("agent.txt"));
    let button = find_on_screen(&mut app, " Refresh ");
    click(&mut app, button);
    assert!(screen_text(&mut app).contains("agent.txt"));
}

/// The app with `a.rs` open in the editor, holding `text`.
fn app_editing(name: &str, text: &str) -> (App, PathBuf) {
    let (mut app, dir) = app_in(name);
    let path = dir.join("a.rs");
    fs::write(&path, text).unwrap();
    app.open_file(&path);
    (app, dir)
}

#[test]
fn ctrl_k_asks_about_the_selection_and_esc_puts_it_away() {
    let (mut app, _) = app_editing("ask", "fn main() {\n    let x = 1;\n}\n");
    press(&mut app, KeyCode::Down, KeyModifiers::NONE);
    press(&mut app, KeyCode::End, KeyModifiers::SHIFT);
    press(&mut app, KeyCode::Char('k'), KeyModifiers::CONTROL);
    let ask = app.ask.as_ref().expect("the popover opens");
    assert_eq!(ask.mode, Mode::Ask);
    assert_eq!(ask.place, "a.rs:2");
    assert!(screen_text(&mut app).contains("Ask Claude · a.rs:2"));

    // Typing goes to the popover, not the file.
    type_text(&mut app, "why?");
    assert_eq!(app.ask.as_ref().unwrap().input.text(), "why?");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    let ask = app.ask.as_ref().unwrap();
    let (id, _) = ask.busy.expect("asking");
    assert_eq!(ask.turns[0].question, "why?");

    // The answer streams in, and a stale request's is dropped.
    app.handle(Event::Assist(id, assist::Reply::Chunk("Because ".into())));
    app.handle(Event::Assist(id + 99, assist::Reply::Chunk("nope".into())));
    app.handle(Event::Assist(id, assist::Reply::Chunk("x is one.".into())));
    assert_eq!(
        app.ask.as_ref().unwrap().turns[0].answer,
        "Because x is one."
    );
    app.handle(Event::Assist(id, assist::Reply::Done(Ok("x is 1.".into()))));
    let ask = app.ask.as_ref().unwrap();
    assert!(ask.busy.is_none());
    assert_eq!(ask.turns[0].answer, "x is 1.");
    assert!(screen_text(&mut app).contains("x is 1."));

    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert!(app.ask.is_none());
    assert_eq!(
        app.editor.docs[0].buf.text(),
        "fn main() {\n    let x = 1;\n}\n"
    );
}

#[test]
fn ctrl_k_on_a_problem_offers_to_fix_it_and_applies_the_edit() {
    let (mut app, _) = app_editing("fix", "fn main() {\n    let x = 1\n}\n");
    let path = app.editor.docs[0].path.clone().unwrap();
    app.editor.diagnostics.insert(
        path,
        vec![lsp::Diagnostic {
            line: 1,
            severity: 1,
            message: "expected `;`\nmore detail".into(),
        }],
    );
    press(&mut app, KeyCode::Down, KeyModifiers::NONE);
    press(&mut app, KeyCode::Char('k'), KeyModifiers::CONTROL);
    let ask = app.ask.as_ref().expect("the popover opens");
    assert_eq!(ask.mode, Mode::Edit);
    assert_eq!(ask.input.text(), "Fix: expected `;`");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    let (id, _) = app.ask.as_ref().unwrap().busy.expect("editing");
    app.handle(Event::Assist(
        id,
        assist::Reply::Edit(Ok("    let x = 1;".into())),
    ));
    assert!(app.ask.is_none());
    let buf = &app.editor.docs[0].buf;
    assert_eq!(buf.text(), "fn main() {\n    let x = 1;\n}\n");
    assert_eq!(buf.selected_text().as_deref(), Some("    let x = 1;"));
    assert!(app.message.as_deref().unwrap().contains("Ctrl+Z"));
}

#[test]
fn an_edit_is_not_applied_once_the_file_has_changed() {
    let (mut app, _) = app_editing("stale-edit", "one\n");
    press(&mut app, KeyCode::Char('k'), KeyModifiers::CONTROL);
    press(&mut app, KeyCode::Tab, KeyModifiers::NONE);
    type_text(&mut app, "two");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    let (id, _) = app.ask.as_ref().unwrap().busy.expect("editing");
    app.editor.docs[0].buf.insert("zero ");
    app.handle(Event::Assist(id, assist::Reply::Edit(Ok("2".into()))));
    let ask = app.ask.as_ref().expect("still open, with the code as text");
    assert!(ask.turns[0].answer.contains("wasn't applied"));
    assert_eq!(app.editor.docs[0].buf.text(), "zero one\n");
}

#[test]
fn suggestions_are_asked_for_only_when_turned_on_and_shown_where_asked() {
    let (mut app, _) = app_editing("suggest", "");
    type_text(&mut app, "fn ma");
    assert!(app.asked_ghost.is_none(), "off by default");
    app.ai_complete = true;
    type_text(&mut app, "i");
    let (id, _) = app.asked_ghost.as_ref().expect("asked");
    let id = *id;
    app.handle(Event::Assist(
        id,
        assist::Reply::Complete(Ok("n() {}\n".into())),
    ));
    assert_eq!(app.editor.ghost_here(), Some("n() {}"));
    press(&mut app, KeyCode::Tab, KeyModifiers::NONE);
    assert_eq!(app.editor.docs[0].buf.text(), "fn main() {}");
}

/// An app in `dir/proj`, so new projects and clones go in `dir`, with its events.
fn project_app(name: &str) -> (App, PathBuf, mpsc::Receiver<Event>) {
    let dir = crate::test_support::dir(&format!("project-{name}"));
    fs::create_dir_all(dir.join("proj")).unwrap();
    let (tx, rx) = mpsc::sync_channel(64);
    (App::new(dir.join("proj"), tx), dir, rx)
}

/// Opens the Project popover and chooses its row that starts with `row`.
fn project_choose(app: &mut App, row: &str) {
    app.run_command(commands::popover_command(Popover::Project));
    let Some(Modal::Pick {
        items, selected, ..
    }) = &mut app.modal
    else {
        panic!("expected the Project popover")
    };
    *selected = (items.iter().position(|item| item.starts_with(row)))
        .unwrap_or_else(|| panic!("no {row} in {items:?}"));
    press(app, KeyCode::Enter, KeyModifiers::NONE);
}

#[test]
fn the_project_popover_switches_to_a_recent_project_or_where_its_shell_went() {
    let (mut app, dir, rx) = project_app("switch");
    let other = dir.join("zebra");
    fs::create_dir_all(other.join("sub")).unwrap();
    let sessions = app.servers.config_path.with_file_name("sessions");
    fs::create_dir_all(&sessions).unwrap();
    for root in [&app.root, &other] {
        let name = format!("{}.json", claude::folder_name(root));
        let saved = json!({"root": root.to_string_lossy()}).to_string();
        fs::write(sessions.join(name), saved).unwrap();
    }
    app.run_command(commands::popover_command(Popover::Project));
    let Some(Modal::Pick { items, .. }) = &app.modal else {
        panic!("expected the Project popover")
    };
    let other_row = other.display().to_string();
    assert!(items.contains(&other_row), "{items:?}");
    assert_eq!(app.is_set(&app.root.display().to_string()), Some(true));
    assert_eq!(app.is_set(&other_row), Some(false));
    type_text(&mut app, "zebra");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(
        app.switch,
        Some(Some(other.clone())),
        "nothing open, so no question"
    );

    app.switch = None;
    app.should_quit = false;
    assert_eq!(SHELL, welcome::SHELL, "the welcome's row says the same");
    project_choose(&mut app, SHELL);
    assert!(matches!(app.modal, Some(Modal::Shell { .. })));
    type_text(&mut app, &format!("cd {}/sub\r", other.display()));
    let sub = other.join("sub");
    pump(
        &mut app,
        &rx,
        |app| matches!(&app.modal, Some(Modal::Shell { cwd, .. }) if *cwd == sub),
    );
    assert!(screen_text(&mut app).contains("/zebra/sub ^O"));
    let narrow = render(&mut app, 40, 20);
    let rows: String = (0..20).map(|row| row_text(&narrow, row)).collect();
    assert!(
        rows.contains(" Open …"),
        "a long folder keeps its end: {rows}"
    );
    assert!(rows.contains("/zebra/sub ^O"), "{rows}");
    press(&mut app, KeyCode::Char('o'), KeyModifiers::CONTROL);
    let Some(Modal::Confirm { title, .. }) = &app.modal else {
        panic!("drawing opened a terminal tab, so it asks")
    };
    assert!(
        title.ends_with(&format!("Open {}?", sub.display())),
        "{title}"
    );
    press(&mut app, KeyCode::Char('y'), KeyModifiers::NONE);
    assert_eq!(app.switch, Some(Some(sub)));

    project_choose(&mut app, SHELL);
    type_text(&mut app, "exit\r");
    pump(&mut app, &rx, |app| app.modal.is_none());
}

#[test]
fn new_projects_and_clones_go_next_to_this_one_and_open() {
    let (mut app, dir, rx) = project_app("new");
    project_choose(&mut app, NEW_PROJECT);
    let Some(Modal::Input { input, .. }) = &app.modal else {
        panic!("expected the folder's prompt")
    };
    assert_eq!(
        input.text(),
        format!("{}/", dir.display()),
        "typed in for you"
    );
    type_text(&mut app, "fresh");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(dir.join("fresh/.git").is_dir(), "{:?}", app.message);
    assert_eq!(app.switch, Some(Some(dir.join("fresh"))));

    app.switch = None;
    app.should_quit = false;
    project_choose(&mut app, NEW_PROJECT);
    type_text(&mut app, "proj");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    fs::write(dir.join("proj/a.txt"), "").unwrap();
    project_choose(&mut app, NEW_PROJECT);
    type_text(&mut app, "proj");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(
        app.message
            .as_ref()
            .is_some_and(|m| m.contains("isn't empty"))
    );
    assert_eq!(app.switch, None);

    let remote = dir.join("remote/lib.git");
    let out = std::process::Command::new("git")
        .args(["init", "-q", "--bare"])
        .arg(&remote)
        .output()
        .unwrap();
    assert!(out.status.success());
    project_choose(&mut app, CLONE);
    type_text(&mut app, &remote.display().to_string());
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(matches!(app.modal, Some(Modal::Wait(_))));
    pump(&mut app, &rx, |app| app.switch.is_some());
    assert_eq!(app.switch, Some(Some(dir.join("lib"))));
    assert!(dir.join("lib/.git").is_dir());

    app.switch = None;
    app.should_quit = false;
    project_choose(&mut app, CLONE);
    type_text(&mut app, &remote.display().to_string());
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(
        app.message
            .as_ref()
            .is_some_and(|m| m.contains("already there"))
    );
}

#[test]
fn run_a_task_types_it_into_a_new_terminal_tab() {
    use crate::panes::term::Tab;
    let (mut app, dir, rx) = project_app("task");
    project_choose(&mut app, RUN_TASK);
    assert!(
        app.message
            .as_ref()
            .is_some_and(|m| m.starts_with("No tasks"))
    );
    fs::write(dir.join("proj/Makefile"), "hello:\n\techo hi\n").unwrap();
    project_choose(&mut app, RUN_TASK);
    let Some(Modal::Pick { items, .. }) = &app.modal else {
        panic!("expected the tasks")
    };
    assert_eq!(items, &["make hello"]);
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!((app.focus, app.claude.tabs.len()), (Focus::Claude, 1));
    pump(&mut app, &rx, |app| match &app.claude.tabs[0] {
        Tab::Run(term) => term.contents().contains("make hello"),
        Tab::Menu { .. } => false,
    });
}

#[test]
fn the_kalipso_window_hears_where_alt_arrows_leave_and_what_to_open() {
    assert_eq!(edge([3, 2, 1], Focus::Files, 0), "first");
    assert_eq!(edge([3, 2, 1], Focus::Files, 2), "first pane");
    assert_eq!(edge([3, 2, 1], Focus::Editor, 1), "");
    assert_eq!(edge([3, 2, 2], Focus::Claude, 0), "last pane");
    assert_eq!(edge([3, 2, 2], Focus::Claude, 1), "last");
    assert_eq!(
        edge([3, 0, 0], Focus::Claude, 0),
        "last",
        "an empty pane is one stop"
    );

    let mut app = test_app();
    let split = commands::named("Split: a terminal on the left").unwrap();
    app.in_window = false;
    app.command_menu();
    let Some(Modal::Pick { items, .. }) = &app.modal else {
        panic!("expected F1's list")
    };
    assert!(
        !items.contains(&split.item()),
        "other terminals can't split"
    );
    app.modal = None;
    app.run_command(split);
    assert_eq!(app.message.as_deref(), Some("Only in the Kalipso window"));
    app.handle(Event::Tick);
    assert!(!app.to_terminal.contains("KALIPSO_EDGE"));

    app.in_window = true;
    app.handle(Event::Tick); // Its first: where Alt+arrows leave, and nothing unsaved.
    assert!(
        app.to_terminal
            .ends_with(&theme::user_var("KALIPSO_UNSAVED", ""))
    );
    app.to_terminal.clear();
    app.run_command(split);
    app.run_command(split);
    let asks = [
        theme::user_var("KALIPSO_DO", "split Left 1"),
        theme::user_var("KALIPSO_DO", "split Left 2"),
    ];
    assert_eq!(
        app.to_terminal,
        asks.concat(),
        "each ask differs from the last"
    );

    app.to_terminal.clear();
    press(&mut app, KeyCode::End, KeyModifiers::ALT);
    assert_eq!(app.focus, Focus::Claude);
    assert_eq!(app.to_terminal, theme::user_var("KALIPSO_EDGE", "last"));
    app.to_terminal.clear();
    app.handle(Event::Tick);
    assert!(
        !app.to_terminal.contains("KALIPSO_EDGE"),
        "only when it changes"
    );
    press(&mut app, KeyCode::Home, KeyModifiers::ALT);
    assert_eq!((app.focus, app.left), (Focus::Files, 0));
    assert!(
        app.to_terminal
            .ends_with(&theme::user_var("KALIPSO_EDGE", "first"))
    );

    // And whether it has unsaved files, which "Quit Kalipso" in its other tabs warns of.
    app.to_terminal.clear();
    app.set_focus(Focus::Editor);
    app.editor.new_untitled();
    type_text(&mut app, "x");
    assert!(
        app.to_terminal
            .ends_with(&theme::user_var("KALIPSO_UNSAVED", "1"))
    );
}

#[test]
fn a_double_click_renames_a_tab_and_a_tab_dropped_on_another_takes_its_place() {
    use MouseButton::Left;
    use MouseEventKind::{Down, Drag, Up};
    let (mut app, dir) = app_in("tabs");
    fs::write(dir.join("a.txt"), "a\n").unwrap();
    fs::write(dir.join("b.txt"), "b\n").unwrap();
    app.editor.open(&dir.join("a.txt")).unwrap();
    app.editor.open(&dir.join("b.txt")).unwrap();

    // Editor tabs: their file is renamed.
    let (a, b) = (
        find_on_screen(&mut app, "a.txt"),
        find_on_screen(&mut app, "b.txt"),
    );
    mouse(&mut app, Down(Left), b);
    mouse(&mut app, Drag(Left), a);
    mouse(&mut app, Up(Left), a);
    let paths: Vec<_> = (app.editor.docs.iter())
        .filter_map(|doc| doc.path.clone())
        .collect();
    assert_eq!(paths, [dir.join("b.txt"), dir.join("a.txt")]);
    assert_eq!(app.editor.active, 0, "the tab moved shows");
    let a = find_on_screen(&mut app, "a.txt");
    click(&mut app, a);
    assert!(app.modal.is_none(), "one click only shows it");
    click(&mut app, a);
    assert!(matches!(&app.modal, Some(Modal::Input { title, .. }) if title == "Rename a.txt to"));
    type_text(&mut app, "c.txt");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(dir.join("c.txt").is_file() && !dir.join("a.txt").exists());
    assert_eq!(app.editor.docs[1].path, Some(dir.join("c.txt")));

    // Terminal tabs: the tab is, and keeps its name in the session. The first draw started tab 1.
    app.claude.new_tab(Kind::Shell, None).unwrap();
    app.claude.new_tab(Kind::Shell, None).unwrap();
    app.set_focus(Focus::Claude);
    let (two, three) = (
        find_on_screen(&mut app, "2 terminal"),
        find_on_screen(&mut app, "3 terminal"),
    );
    mouse(&mut app, Down(Left), three);
    mouse(&mut app, Drag(Left), two);
    assert!(app.selection.is_none(), "dragging a tab selects no text");
    mouse(&mut app, Up(Left), two);
    let numbers: Vec<u64> = app.claude.programs().iter().map(|tab| tab.number).collect();
    assert_eq!(numbers, [1, 3, 2]);
    // The titles number tabs by place, so the moved tab is now 2 and the one it passed is 3.
    let (two, three) = (
        find_on_screen(&mut app, "2 terminal"),
        find_on_screen(&mut app, "3 terminal"),
    );
    assert!(two.0 < three.0, "numbered left to right: {two:?} {three:?}");
    click(&mut app, two);
    click(&mut app, two);
    assert!(
        matches!(&app.modal, Some(Modal::Input { title, .. }) if title.starts_with("Rename tab 2 to"))
    );
    type_text(&mut app, "server");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(screen_text(&mut app).contains("2 server"));
    app.handle(Event::Tick);
    let path = session::file(&app.servers.config_path, &app.root);
    let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["tabs"][1]["name"], "server", "{saved}");
    assert_eq!(saved["tabs"][2].get("name"), None);
    let (tx, _rx) = mpsc::sync_channel(8);
    let mut again = App::new(dir.clone(), tx.clone());
    again.servers = Servers::with_config(dir.clone(), tx, app.servers.config_path.clone());
    again.restore_session();
    assert_eq!(
        again.claude.name(2).as_deref(),
        Some("server"),
        "reopened as tab 2, with its name"
    );
    drop(again);

    app.claude.rename(3, " ");
    assert_eq!(
        app.claude.name(3).as_deref(),
        Some("terminal"),
        "back to its own"
    );
}

/// The screen's rows, as `screen_text` draws them.
fn screen_rows(app: &mut App) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(140, 40)).unwrap();
    terminal.draw(|frame| app.draw(frame)).unwrap();
    let buffer = terminal.backend().buffer();
    (0..40)
        .map(|row| (0..140).map(|col| buffer[(col, row)].symbol()).collect())
        .collect()
}

/// Whether a row of the screen shows `label`, then `keys` as a keycap.
fn shows_row(rows: &[String], label: &str, keys: &str) -> bool {
    let cap = format!(" {keys} ");
    (rows.iter()).any(|row| row.find(label).is_some_and(|at| row[at..].contains(&cap)))
}

const ALT_SHIFT: KeyModifiers = KeyModifiers::ALT.union(KeyModifiers::SHIFT);

#[test]
fn a_right_click_on_an_editor_tab_opens_its_menu_and_its_keys_reopen_duplicate_and_rename() {
    use MouseEventKind::Down;
    let (mut app, dir) = app_in("tab-menu");
    fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
    fs::write(dir.join("b.txt"), "b\n").unwrap();
    app.editor.open(&dir.join("a.txt")).unwrap();
    app.editor.go_to(1, |_| 2);
    app.editor.open(&dir.join("b.txt")).unwrap();
    let paths = |app: &App| -> Vec<PathBuf> {
        (app.editor.docs.iter())
            .filter_map(|doc| doc.path.clone())
            .collect()
    };

    let a = find_on_screen(&mut app, "a.txt");
    mouse(&mut app, Down(MouseButton::Right), a);
    assert_eq!(popover_open(&app), Some(Popover::Tab));
    assert_eq!(app.editor.active, 0, "the tab clicked shows");
    let rows = screen_rows(&mut app);
    for (label, keys) in [
        ("New tab", "Alt+T"),
        ("Reopen the tab closed last", "Alt+Shift+T"),
        ("Duplicate", "Alt+Shift+D"),
        ("Rename", "Alt+Shift+R"),
        ("Close", "Alt+W"),
    ] {
        assert!(shows_row(&rows, label, keys), "{label} {keys}");
    }
    type_text(&mut app, "close");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(paths(&app), [dir.join("b.txt")]);

    press(&mut app, KeyCode::Char('T'), ALT_SHIFT);
    assert_eq!(paths(&app), [dir.join("b.txt"), dir.join("a.txt")]);
    let cursor = app.editor.doc().unwrap().buf.cursor;
    assert_eq!((cursor.line, cursor.col), (1, 2), "back where it was");
    press(&mut app, KeyCode::Char('T'), ALT_SHIFT);
    assert_eq!(app.message.as_deref(), Some("No closed tab to reopen"));
    press(&mut app, KeyCode::Char('w'), KeyModifiers::ALT);
    assert_eq!(paths(&app), [dir.join("b.txt")]);
    press(&mut app, KeyCode::Char('u'), KeyModifiers::ALT);
    assert_eq!(
        paths(&app),
        [dir.join("b.txt"), dir.join("a.txt")],
        "Alt+U too"
    );

    // A copy beside it, with what isn't saved yet.
    type_text(&mut app, "x");
    press(&mut app, KeyCode::Char('D'), ALT_SHIFT);
    let copy = dir.join("a copy.txt");
    assert_eq!(fs::read_to_string(&copy).unwrap(), "one\ntwxo\n");
    assert_eq!(app.editor.docs[app.editor.active].path, Some(copy));
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "one\ntwo\n");

    press(&mut app, KeyCode::Char('R'), ALT_SHIFT);
    assert!(
        matches!(&app.modal, Some(Modal::Input { title, .. }) if title == "Rename a copy.txt to")
    );
}

#[test]
fn a_right_click_on_a_terminal_tab_opens_its_menu_and_its_keys_reopen_duplicate_and_rename() {
    use MouseEventKind::Down;
    let mut app = test_app();
    screen_text(&mut app); // The first draw starts tab 1.
    app.claude.new_tab(Kind::Shell, None).unwrap();
    app.set_focus(Focus::Editor);
    let kinds =
        |app: &App| -> Vec<Kind> { app.claude.programs().iter().map(|tab| tab.kind).collect() };

    let two = find_on_screen(&mut app, "2 terminal");
    mouse(&mut app, Down(MouseButton::Right), two);
    assert_eq!(popover_open(&app), Some(Popover::Tab));
    assert_eq!((app.focus, app.claude.active), (Focus::Claude, 1));
    type_text(&mut app, "duplicate");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(kinds(&app)[1..], [Kind::Shell, Kind::Shell]);
    assert_eq!(app.claude.active, 2, "the new tab shows");

    app.claude.rename(app.claude.programs()[2].number, "server");
    app.handle(alt(KeyCode::Char('w')));
    assert_eq!(app.claude.tabs.len(), 2);
    press(&mut app, KeyCode::Char('T'), ALT_SHIFT);
    assert_eq!(kinds(&app)[1..], [Kind::Shell, Kind::Shell]);
    assert!(screen_text(&mut app).contains("3 server"), "with its name");

    press(&mut app, KeyCode::Char('R'), ALT_SHIFT);
    assert!(
        matches!(&app.modal, Some(Modal::Input { title, .. }) if title.starts_with("Rename tab 3 to"))
    );
}

#[test]
fn the_kalipso_window_s_tabs_are_on_the_top_row_with_a_menu_and_move_by_dragging() {
    use MouseButton::{Left, Middle, Right};
    use MouseEventKind::{Down, Drag, Up};
    let mut app = test_app();
    app.in_window = true;
    app.window_pane = Some(7);
    let record = session::window_file(&app.servers.config_path);
    let write = |tabs: Value| fs::write(&record, json!([{"active": 0, "tabs": tabs}]).to_string());
    write(json!([
        {"pane": 3, "root": "/x/tides", "title": "tides", "agents": "1 0 0 0"},
        {"pane": 7, "root": "/x/harbor", "title": "harbor"},
        {"pane": 9, "cwd": "/x", "title": "zsh"},
    ]))
    .unwrap();
    app.handle(Event::Tick);
    let top = screen_rows(&mut app).remove(0);
    assert!(
        top.starts_with(" 1: tides ?1  2: harbor  3: zsh  + "),
        "{top}"
    );
    assert!(
        app.to_terminal
            .contains(&theme::user_var("KALIPSO_TABS", "1"))
    );

    app.to_terminal.clear();
    let zsh = find_on_screen(&mut app, "3: zsh");
    click(&mut app, zsh);
    assert_eq!(
        app.to_terminal,
        theme::user_var("KALIPSO_DO", "activate 9 1")
    );
    app.to_terminal.clear();
    mouse(&mut app, Down(Middle), zsh);
    assert_eq!(app.to_terminal, theme::user_var("KALIPSO_DO", "close 9 2"));
    app.to_terminal.clear();
    let plus = app.window_hits.rect(3).unwrap();
    mouse(&mut app, Down(Left), (plus.x + 1, plus.y));
    assert_eq!(app.to_terminal, theme::user_var("KALIPSO_DO", "tab 3"));

    // Its menu acts on the tab clicked, not on this one.
    app.to_terminal.clear();
    let tides = find_on_screen(&mut app, "1: tides");
    mouse(&mut app, Down(Right), tides);
    assert_eq!(popover_open(&app), Some(Popover::ProjectTab));
    let rows = screen_rows(&mut app);
    for (label, keys) in [
        ("New project tab", "Ctrl+Shift+T"),
        ("Reopen the tab closed last", "Ctrl+Shift+R"),
        ("Duplicate", "Ctrl+Shift+D"),
        ("Rename", "Alt+R"),
        ("Close", "Ctrl+Shift+W"),
    ] {
        assert!(shows_row(&rows, label, keys), "{label} {keys}");
    }
    type_text(&mut app, "duplicate");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(app.modal.is_none());
    assert_eq!(
        app.to_terminal,
        theme::user_var("KALIPSO_DO", "duplicate 3 4")
    );

    // Dragged onto another tab, it takes its place, at once.
    app.to_terminal.clear();
    mouse(&mut app, Down(Left), tides);
    mouse(&mut app, Drag(Left), zsh);
    assert!(app.selection.is_none(), "dragging a tab selects no text");
    mouse(&mut app, Up(Left), zsh);
    assert_eq!(app.to_terminal, theme::user_var("KALIPSO_DO", "move 3 2 5"));
    let top = screen_rows(&mut app).remove(0);
    assert!(top.starts_with(" 1: harbor  2: zsh  3: tides ?1 "), "{top}");

    // The window's own Ctrl+Shift+W closes this one, as Ctrl+Q quits.
    press(
        &mut app,
        KeyCode::Char('W'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert!(matches!(&app.modal, Some(Modal::Confirm { title, .. }) if title.ends_with("Quit?")));
    app.modal = None;

    // Alone in the window, it leaves the tabs to the window's own tab bar.
    app.to_terminal.clear();
    write(json!([{"pane": 7, "root": "/x/harbor", "title": "harbor"}])).unwrap();
    app.handle(Event::Tick);
    assert!(!screen_text(&mut app).contains("1: harbor"));
    assert_eq!(app.to_terminal, theme::user_var("KALIPSO_TABS", ""));
}

#[test]
fn a_second_tab_on_a_project_starts_afresh_and_leaves_its_session_to_the_first() {
    let (mut app, dir) = app_in("fresh");
    fs::write(dir.join("a.txt"), "a\n").unwrap();
    app.editor.open(&dir.join("a.txt")).unwrap();
    app.handle(Event::Tick);
    let path = session::file(&app.servers.config_path, &app.root);
    let saved = fs::read(&path).unwrap();

    let (tx, _rx) = mpsc::sync_channel(8);
    let mut second = App::new(dir.clone(), tx.clone());
    second.servers = Servers::with_config(dir.clone(), tx, app.servers.config_path.clone());
    second.fresh = true;
    second.restore_session();
    assert!(second.editor.docs.is_empty(), "nothing reopened");
    fs::write(dir.join("b.txt"), "b\n").unwrap();
    second.editor.open(&dir.join("b.txt")).unwrap();
    second.handle(Event::Tick);
    assert_eq!(
        fs::read(&path).unwrap(),
        saved,
        "the first's session is kept"
    );
}

#[test]
fn an_update_answered_in_one_window_tab_goes_away_in_the_others() {
    let (mut tides, _) = app_in("answer-tides");
    let (mut harbor, _) = app_in("answer-harbor");
    harbor.servers.config_path = tides.servers.config_path.clone();
    let idle = |app: &mut App| (0..OFFER_UPDATE_WHEN_IDLE).for_each(|_| app.handle(Event::Tick));
    let offered = |app: &App| matches!(app.modal, Some(Modal::Confirm { .. }));
    for app in [&mut tides, &mut harbor] {
        app.in_window = true;
        app.handle(Event::Update("v9.0.0".into()));
        idle(app);
        assert!(offered(app));
    }

    type_text(&mut harbor, "n");
    tides.handle(Event::Tick);
    assert!(tides.modal.is_none(), "no in one tab is no in all");
    tides.handle(Event::Update("v9.0.0".into()));
    idle(&mut tides);
    assert!(
        tides.modal.is_none(),
        "not asked again before the next hourly check"
    );
    tides.handle(Event::Update("v9.1.0".into()));
    idle(&mut tides);
    assert!(offered(&tides), "a newer release is asked about");

    harbor.handle(Event::Update("v9.1.0".into()));
    idle(&mut harbor);
    type_text(&mut tides, "y");
    assert!(matches!(tides.modal, Some(Modal::Wait(_))), "updating");
    harbor.handle(Event::Tick);
    assert!(
        harbor.modal.is_none(),
        "yes too, so a second install can't start"
    );
}

#[test]
fn a_paste_is_dropped_files_only_when_it_names_nothing_but_files_that_exist() {
    let dir = crate::test_support::dir("app-dropped-files");
    let (spaced, plain) = (dir.join("a b.txt"), dir.join("c.txt"));
    fs::write(&spaced, "").unwrap();
    fs::write(&plain, "").unwrap();
    // WezTerm escapes spaces, GNOME's terminals quote and add a space.
    let wezterm = format!("{} {}", spaced.display(), plain.display()).replacen(' ', "\\ ", 1);
    assert_eq!(dropped_files(&wezterm), Some(vec![spaced.clone(), plain]));
    assert_eq!(
        dropped_files(&format!("'{}' ", spaced.display())),
        Some(vec![spaced])
    );
    assert_eq!(dropped_files("some words"), None);
    assert_eq!(
        dropped_files(&dir.join("gone.txt").display().to_string()),
        None
    );
    assert_eq!(dropped_files(" "), None);
}

#[test]
fn files_dropped_on_the_window_go_to_the_focused_pane() {
    let (mut app, dir) = app_in("drop");
    fs::create_dir(dir.join("src")).unwrap();
    let outside = crate::test_support::dir("app-drop-outside");
    let file = outside.join("a b.txt");
    fs::write(&file, "dropped").unwrap();
    let pasted = file.display().to_string().replace(' ', "\\ ");
    let paste = |app: &mut App| app.handle(Event::Input(TermEvent::Paste(pasted.clone())));
    app.files.refresh();

    app.set_focus(Focus::Editor);
    paste(&mut app);
    assert!(app.editor.docs.is_empty(), "the keyboard pastes text");

    app.handle(Event::Input(TermEvent::FocusLost));
    paste(&mut app);
    assert_eq!(
        app.editor.docs[app.editor.active].path.as_deref(),
        Some(file.as_path())
    );

    app.set_focus(Focus::Files);
    paste(&mut app);
    let Some(Modal::Confirm { title, .. }) = &app.modal else {
        panic!("a move into the project wasn't asked");
    };
    assert!(title.ends_with("a b.txt into src/?"), "{title}");
    type_text(&mut app, "y");
    let moved = dir.join("src/a b.txt");
    assert!(moved.is_file() && !file.exists());
    assert_eq!(
        app.editor.docs[app.editor.active].path.as_deref(),
        Some(moved.as_path())
    );
}

#[test]
fn agents_working_when_kalipso_closed_are_asked_about_once_it_reopens() {
    use std::time::Duration;
    let (mut app, dir) = app_in("carry-on");
    let config = app.servers.config_path.clone();
    let path = session::file(&config, &app.root);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    // Codex picks up its last session in the folder, but only in its first tab; a Claude tab
    // without its conversation starts a new one; a terminal's work isn't an agent's.
    let tabs = json!([
        {"kind": "codex", "session": null, "working": true},
        {"kind": "codex", "session": null, "working": true},
        {"kind": "claude", "session": null, "working": true},
        {"kind": "terminal", "session": null, "working": true},
    ]);
    let saved = json!({"root": app.root.to_string_lossy(), "tabs": tabs});
    fs::write(&path, saved.to_string()).unwrap();
    let read = || serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap();
    let name = app.project_name();
    let title = |app: &App| match &app.modal {
        Some(Modal::Confirm {
            title,
            then: Then::CarryOn,
        }) => title.clone(),
        _ => String::new(),
    };

    app.restore_session();
    app.handle(Event::Tick);
    assert_eq!(
        title(&app),
        format!("1 agent was interrupted in {name}. Tell it to continue?"),
        "only the agent that picks up where it was"
    );
    assert_eq!(read()["tabs"][0]["working"], true, "kept, to ask again");
    press(&mut app, KeyCode::Char('n'), KeyModifiers::NONE);
    assert!(app.modal.is_none());
    app.handle(Event::Tick);
    assert!(app.modal.is_none(), "asked once");
    assert_eq!(read()["tabs"][0].get("working"), None, "a no forgets it");

    // In the Kalipso window, the other projects count too, and one answer in any tab does.
    fs::write(&path, saved.to_string()).unwrap();
    let site = dir.join("site");
    let site_file = session::file(&config, &site);
    let site_tabs =
        json!([{"kind": "codex", "working": true}, {"kind": "claude", "working": true}]);
    let site_saved = json!({"root": site.to_string_lossy(), "tabs": site_tabs});
    fs::write(site_file, site_saved.to_string()).unwrap();
    let record =
        json!([{"active": 0, "tabs": [{"pane": 7, "root": app.root}, {"pane": 8, "root": site}]}]);
    fs::write(session::window_file(&config), record.to_string()).unwrap();
    session::answer_carry_on(&config, false); // From an earlier time, which doesn't count.
    let answered = fs::File::options()
        .append(true)
        .open(dir.with_file_name("continue-answered"));
    let old = SystemTime::now() - Duration::from_secs(3600);
    answered.map(|file| file.set_modified(old)).ok();
    let (tx, _rx) = mpsc::sync_channel(8);
    let mut again = App::new(dir.clone(), tx.clone());
    again.servers = Servers::with_config(dir.clone(), tx, config.clone());
    again.in_window = true;
    again.window_pane = Some(7);
    again.restore_session();
    again.ask_to_carry_on();
    assert_eq!(
        title(&again),
        format!("3 agents were interrupted in {name} and site. Tell them to continue?")
    );
    // A tab the reopening window records late, as with many, joins the question.
    let api = dir.join("api");
    let api_saved =
        json!({"root": api.to_string_lossy(), "tabs": [{"kind": "codex", "working": true}]});
    fs::write(session::file(&config, &api), api_saved.to_string()).unwrap();
    let tabs = [(7, &app.root), (8, &site), (9, &api)]
        .map(|(pane, root)| json!({"pane": pane, "root": root}));
    fs::write(
        session::window_file(&config),
        json!([{"active": 0, "tabs": tabs}]).to_string(),
    )
    .unwrap();
    again.ask_to_carry_on();
    assert_eq!(
        title(&again),
        format!("4 agents were interrupted in {name}, site and api. Tell them to continue?")
    );
    again.carry_since = Some(SystemTime::now() - Duration::from_secs(1)); // The file's time is coarse.
    session::answer_carry_on(&config, true); // In site's tab.
    again.ask_to_carry_on();
    assert!(again.modal.is_none(), "put away");
    assert_eq!(again.claude.interrupted(), 0);
    assert!(again.claude.saved().0[0].3, "to be told once it's ready");
}

#[test]
fn the_carry_on_question_names_the_projects_that_fit_on_one_line() {
    let projects = |names: &[&str]| -> Vec<(String, usize)> {
        names.iter().map(|name| (name.to_string(), 2)).collect()
    };
    assert_eq!(
        carry_on_question(&[("api".to_owned(), 1)]),
        "1 agent was interrupted in api. Tell it to continue?"
    );
    let window = [
        "kalipso",
        "quantika",
        "nexow-studio",
        "metagora",
        "onelove",
        "claude-jobs",
    ];
    let question = carry_on_question(&projects(&window));
    assert_eq!(
        question,
        "12 agents were interrupted in kalipso, quantika and 4 more. Tell them to continue?"
    );
    assert!(question.chars().count() <= CARRY_ON_WIDTH, "{question}");
    let long = projects(&["a-project-with-a-very-long-name-that-takes-the-whole-line-by-itself"]);
    assert_eq!(
        carry_on_question(&long),
        "2 agents were interrupted in 1 project. Tell them to continue?"
    );
}

// ---------------------------------------------------------------------------------------------
// More of the app: layout and its helpers, every prompt and popover, the footer at exact widths,
// and what workers send back. Kept together at the end of the file.
// ---------------------------------------------------------------------------------------------

/// The footer's ten buttons, as they draw when they all fit.
const FOOTER_BUTTONS: &str =
    " Project ▴  Keys ▴  Find  Search  Claude ▴  Skills ▴  Git ▴  Layout ▴  Theme ▴  Stats ▴ ";

/// The footer's version, at its right end.
fn version_tag() -> String {
    format!("  v{} ▴ ", env!("CARGO_PKG_VERSION"))
}

/// The last row of a `width`×`height` screen.
fn footer_text(app: &mut App, width: u16, height: u16) -> String {
    row_text(&render(app, width, height), height - 1)
}

/// The open list's selected row, as an index into what it shows.
fn picked_index(app: &App) -> usize {
    match &app.modal {
        Some(Modal::Pick { selected, .. }) => *selected,
        _ => panic!("no list is open"),
    }
}

/// The open list's title and rows.
fn listed(app: &App) -> (String, Vec<String>) {
    match &app.modal {
        Some(Modal::Pick { title, items, .. }) => (title.clone(), items.clone()),
        _ => panic!("no list is open"),
    }
}

/// Selects the open list's row that is `row`, then presses Enter on it.
fn choose_listed(app: &mut App, row: &str) {
    let Some(Modal::Pick {
        items,
        shown,
        selected,
        ..
    }) = &mut app.modal
    else {
        panic!("no list is open")
    };
    *selected = (shown.iter().position(|&index| items[index] == row))
        .unwrap_or_else(|| panic!("no {row} in {items:?}"));
    press(app, KeyCode::Enter, KeyModifiers::NONE);
}

/// The open prompt's title and what is typed in it.
fn prompt(app: &App) -> (String, String) {
    match &app.modal {
        Some(Modal::Input { title, input, .. }) => (title.clone(), input.text()),
        _ => panic!("no prompt is open"),
    }
}

/// The open question's title.
fn question(app: &App) -> String {
    match &app.modal {
        Some(Modal::Confirm { title, .. }) => title.clone(),
        _ => panic!("no question is open"),
    }
}

/// Selects the Explorer's row named `name`.
fn select_row(app: &mut App, name: &str) {
    app.files.selected = (app.files.rows.iter().position(|row| row.name == name))
        .unwrap_or_else(|| panic!("no {name} in the Explorer"));
}

/// Whether the first Terminal tab's screen shows `text`.
fn terminal_shows(app: &App, text: &str) -> bool {
    match app.claude.tabs.first() {
        Some(term::Tab::Run(term)) => term.contents().contains(text),
        _ => false,
    }
}

/// Waits until the active Terminal tab's program works in `dir`, as a new shell gets there just
/// after it starts.
fn wait_for_cwd(app: &App, dir: &Path) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.claude.active_cwd().as_deref() != Some(dir) {
        assert!(Instant::now() < deadline, "the shell never got to {dir:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn paste_event(text: &str) -> Event {
    Event::Input(TermEvent::Paste(text.to_owned()))
}

#[test]
fn a_project_row_or_typed_folder_names_a_home_folder_an_absolute_one_or_one_in_the_base() {
    let home = home();
    assert_eq!(
        project_in("~/code/kalipso"),
        Some(home.join("code/kalipso"))
    );
    assert_eq!(
        project_in("~"),
        Some(home.clone()),
        "the home folder itself"
    );
    assert_eq!(project_in("/srv/app"), Some(PathBuf::from("/srv/app")));
    assert_eq!(project_in(SHELL), None, "a row that isn't a folder");
    assert_eq!(project_in("relative/dir"), None);
    let base = Path::new("/work");
    assert_eq!(typed_folder("fresh", base), PathBuf::from("/work/fresh"));
    assert_eq!(
        typed_folder("/elsewhere/x", base),
        PathBuf::from("/elsewhere/x")
    );
    assert_eq!(typed_folder("~/x", base), home.join("x"));
}

#[test]
fn the_panes_share_the_width_and_their_borders_and_the_footer_are_found_by_the_mouse() {
    let areas = Areas::compute(Rect::new(0, 0, 100, 30), None, 0.18, 0.4);
    assert_eq!(areas.files, Rect::new(0, 0, 18, 29));
    assert_eq!(areas.editor, Rect::new(18, 0, 42, 29));
    assert_eq!(areas.claude, Rect::new(60, 0, 40, 29));
    assert_eq!(areas.status, Rect::new(0, 29, 100, 1), "the footer's row");

    assert_eq!(
        areas.border_at(17, 3),
        Some((Focus::Files, 1)),
        "its last column"
    );
    assert_eq!(
        areas.border_at(18, 3),
        Some((Focus::Files, 0)),
        "or the next"
    );
    assert_eq!(areas.border_at(16, 3), None);
    assert_eq!(areas.border_at(59, 10), Some((Focus::Claude, 1)));
    assert_eq!(areas.border_at(60, 10), Some((Focus::Claude, 0)));
    assert_eq!(areas.border_at(18, 29), None, "not on the footer");

    assert_eq!(areas.pane_at(0, 0), Some(Focus::Files));
    assert_eq!(areas.pane_at(17, 28), Some(Focus::Files));
    assert_eq!(areas.pane_at(18, 0), Some(Focus::Editor));
    assert_eq!(areas.pane_at(99, 28), Some(Focus::Claude));
    assert_eq!(areas.pane_at(5, 29), None, "the footer isn't a pane");

    // A hidden Explorer has no border to drag.
    let areas = Areas::compute(Rect::new(0, 0, 100, 30), None, 0.0, 0.4);
    assert!(areas.files.is_empty());
    assert_eq!(areas.editor, Rect::new(0, 0, 60, 29));
    assert_eq!(areas.border_at(0, 5), None);
    assert_eq!(areas.border_at(59, 5), Some((Focus::Claude, 1)));
}

#[test]
fn the_files_menu_rows_drop_the_prefix_and_start_with_a_capital() {
    let row = |name| file_menu_row(commands::named(name).unwrap());
    assert_eq!(row("Files: new file"), "New file  n");
    assert_eq!(row("Files: move to the Trash"), "Move to the Trash  Delete");
    assert_eq!(
        row("Files: collapse all folders"),
        "Collapse all folders  C"
    );
}

#[test]
fn opacity_rows_name_their_percent_and_saved_widths_must_be_shares() {
    assert_eq!(opacity_in("Window opacity: 85%"), Some(85));
    assert_eq!(opacity_in("Window opacity: 70% (default)"), Some(70));
    assert_eq!(opacity_in("Window opacity: lots"), None);
    assert_eq!(opacity_in("Theme: Netrunner"), None);

    let panes = |files: f64, claude: f64| json!({"panes": {"files": files, "claude": claude}});
    assert_eq!(saved_widths(&panes(0.25, 0.5)), (0.25, 0.5));
    assert_eq!(
        saved_widths(&panes(0.95, -0.1)),
        (0.18, 0.4),
        "a share past nine tenths, or below none, is the default's"
    );
    assert_eq!(saved_widths(&json!({"panes": "wide"})), (0.18, 0.4));
}

#[test]
fn git_status_letters_sort_conflicts_staged_and_changed_files_as_vs_code_does() {
    for (code, kind) in [
        ("UU", (0, '!')),
        ("AU", (0, '!')),
        ("AA", (0, '!')),
        ("DD", (0, '!')),
        ("??", (2, 'U')),
        ("A ", (1, 'A')),
        ("R ", (1, 'R')),
        (" M", (2, 'M')),
        ("MD", (2, 'D')),
        (" D", (2, 'D')),
    ] {
        assert_eq!(change_kind(code), kind, "{code:?}");
    }
}

#[test]
fn comparing_branches_lists_the_commits_then_the_files_each_keyed_by_kind() {
    let comparison = git::Comparison {
        base: "main".into(),
        head: "side".into(),
        commits: vec![git::LogLine {
            hash: "abc1234".into(),
            subject: "add b".into(),
            date: "2 hours ago".into(),
        }],
        files: vec![
            ("A".into(), "b.txt".into()),
            ("D".into(), "old/gone.txt".into()),
        ],
        counts: HashMap::from([("b.txt".to_owned(), (3, 0))]),
    };
    let rows = compare_rows(&comparison, 40);
    let keys: Vec<&str> = rows.iter().map(|(_, key)| key.as_str()).collect();
    assert_eq!(keys, ["", "c:abc1234", "", "f:b.txt", "f:old/gone.txt"]);
    let text: Vec<String> = rows.iter().map(|(line, _)| line.to_string()).collect();
    assert!(text[0].starts_with("Commits 1 ─"), "{}", text[0]);
    assert!(
        text[1].starts_with("abc1234 add b") && text[1].ends_with("2h"),
        "the commit's age is short: {}",
        text[1]
    );
    assert!(text[2].starts_with("Files 2 ─"), "{}", text[2]);
    assert!(
        text[3].starts_with("b.txt") && text[3].ends_with("+3 A"),
        "{}",
        text[3]
    );
    assert!(
        text[4].starts_with("gone.txt old") && text[4].ends_with(" D"),
        "the folder after the name: {}",
        text[4]
    );
    for (line, _) in &rows {
        assert_eq!(line.width(), 40, "{line}");
    }
}

#[test]
fn a_commit_shows_its_names_in_the_history_and_its_details_under_it() {
    use ratatui::widgets::Widget;
    let mut commit = git::Commit {
        hash: "a".repeat(40),
        short: "aaaaaaa".into(),
        parents: vec!["b".repeat(40), "c".repeat(40)],
        refs: vec![
            Ref::Head(Some("main".into())),
            Ref::Remote("origin/main".into()),
            Ref::Tag("v1".into()),
        ],
        author: "Ada".into(),
        email: "ada@example.com".into(),
        date: "2026-12-22 10:00".into(),
        age: "3 hours ago".into(),
        subject: "Merge side".into(),
        body: "line one\nline two".into(),
    };
    let names: String = ref_spans(&commit.refs)
        .iter()
        .map(|span| span.content.as_ref())
        .collect();
    assert_eq!(names, "(HEAD -> main, origin/main, tag: v1) ");
    assert!(ref_spans(&[]).is_empty(), "no names, no brackets");

    let rows = history_rows(std::slice::from_ref(&commit), 6);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].1, "aaaaaaa", "keyed by its short hash");
    let row = rows[0].0.to_string();
    assert!(
        row.ends_with("aaaaaaa (HEAD -> main, origin/main, tag: v1) Merge side  Ada, 3 hours ago"),
        "{row}"
    );

    let details = |commit: &git::Commit| -> Vec<String> {
        let mut buffer = ScreenBuffer::empty(Rect::new(0, 0, 50, 10));
        commit_details(commit).render(buffer.area, &mut buffer);
        (0..10)
            .map(|row| row_text(&buffer, row).trim_end().to_owned())
            .collect()
    };
    assert_eq!(
        details(&commit),
        [
            "─".repeat(50),
            "a".repeat(40),
            "Ada <ada@example.com>".to_owned(),
            "2026-12-22 10:00 (3 hours ago)".to_owned(),
            "Merges bbbbbbb, ccccccc".to_owned(),
            "(HEAD -> main, origin/main, tag: v1)".to_owned(),
            "Merge side".to_owned(),
            "line one".to_owned(),
            "line two".to_owned(),
            String::new(),
        ]
    );
    commit.parents.truncate(1);
    commit.refs.clear();
    commit.body.clear();
    let shown = details(&commit);
    assert_eq!(shown[4], "Parent bbbbbbb", "one parent isn't a merge");
    assert_eq!(shown[5], "Merge side", "no names, no line for them");
}

#[test]
fn a_project_tab_s_mark_shows_how_many_agents_wait_or_else_the_worst_state() {
    let mark = |counts| agents_mark(counts).content.into_owned();
    assert_eq!(mark([0, 0, 0, 0]), "", "nothing running");
    assert_eq!(mark([2, 1, 1, 1]), "?2", "waiting on an answer comes first");
    assert_eq!(agents_mark([2, 0, 0, 0]).style.bg, Some(Color::Yellow));
    assert_eq!(mark([0, 1, 1, 1]), "✗", "then a failure");
    assert_eq!(mark([0, 1, 1, 0]), "●", "then work");
    assert_eq!(mark([0, 0, 3, 0]), "✓", "then done");
}

#[test]
fn a_pane_s_border_has_its_title_and_the_project_s_name_only_when_both_fit() {
    use ratatui::widgets::Widget;
    let top = |block: Block<'static>, width: u16| {
        let mut buffer = ScreenBuffer::empty(Rect::new(0, 0, width, 3));
        block.render(buffer.area, &mut buffer);
        (row_text(&buffer, 0), buffer)
    };
    let named = |width| {
        let sides = Focus::Editor.title().width() as u16;
        with_name(
            pane_block(Focus::Editor.title(), false),
            sides,
            width,
            "proj",
        )
    };
    assert_eq!(top(named(20), 20).0, "╭ 2 Editor ────────╮");
    assert!(!top(named(31), 31).0.contains("proj"), "one column short");
    let (row, _) = top(named(32), 32);
    assert!(
        row.starts_with("╭ 2 Editor ─") && row.contains(" proj "),
        "{row}"
    );

    let (_, plain) = top(pane_block(Focus::Files.title(), false), 20);
    assert_eq!(plain[(0, 0)].fg, Color::DarkGray, "a faint border");
    assert_eq!(plain[(1, 0)].fg, Color::Gray);
    assert!(!plain[(1, 0)].modifier.contains(Modifier::BOLD));
    let (row, focused) = top(pane_block(Focus::Files.title(), true), 20);
    assert!(row.starts_with("╭ 1 Explorer "), "{row}");
    assert!(
        focused[(1, 0)].modifier.contains(Modifier::BOLD),
        "the focused pane's title is bold"
    );
}

#[test]
fn the_git_popover_s_title_sums_up_the_branch_and_its_rows_are_the_git_tabs_commands() {
    let (mut app, dir) = app_in("git-summary");
    let title = |app: &mut App| {
        app.open_popover(Popover::Git);
        let (title, items) = listed(app);
        app.modal = None;
        (title, items)
    };
    assert_eq!(title(&mut app).0, "Not a git repository");
    app.repo = true;
    assert_eq!(title(&mut app).0, "⎇ detached HEAD · 0 changed");
    app.branch = Some("main".into());
    app.upstream = Some((0, 0));
    app.status = vec![
        (" M".into(), dir.join("a.txt")),
        ("??".into(), dir.join("b.txt")),
    ];
    assert_eq!(
        title(&mut app).0,
        "⎇ main · 2 changed",
        "even with its upstream"
    );
    app.upstream = Some((3, 0));
    let (title, items) = title(&mut app);
    assert_eq!(title, "⎇ main ↑3 ↓0 · 2 changed");

    let git_commands = (commands::COMMANDS.iter())
        .filter(|command| matches!(command.place, Place::Left(tab) if tab != 0))
        .count();
    assert_eq!(items.len(), git_commands);
    assert!(items.contains(&"Changes: compare two branches  b".to_owned()));
    assert!(items.contains(&"History: find a commit  /".to_owned()));
    assert!(!items.iter().any(|item| item.starts_with("Files:")));
}

#[test]
fn the_keys_popover_lists_the_focused_pane_s_and_tab_s_keys() {
    let (mut app, _) = app_in("keys-popover");
    let keys = |app: &mut App| {
        app.open_popover(Popover::Keys);
        let listed = listed(app);
        app.modal = None;
        listed
    };
    let (title, items) = keys(&mut app);
    assert_eq!(title, "Keys in 1 Explorer");
    let has = |items: &[String], row: &str| items.iter().any(|item| item == row);
    assert!(has(&items, "Files: new file  n"));
    assert!(has(&items, "Explorer: next tab  Shift+→"));
    assert!(
        has(&items, "Quit  Ctrl+Q"),
        "and the keys that work anywhere"
    );
    assert!(!has(&items, "Changes: reload  R"), "not another tab's");
    assert!(
        !items
            .iter()
            .any(|item| item.starts_with("Close the project tab")),
        "nor the Kalipso window's, outside it"
    );

    app.left = CHANGES;
    let (_, items) = keys(&mut app);
    assert!(has(&items, "Changes: reload  R"));
    assert!(!has(&items, "Files: new file  n"));
    assert!(!has(&items, "History: reload  R"));

    app.focus = Focus::Claude;
    let (title, items) = keys(&mut app);
    assert_eq!(title, "Keys in 3 Terminal");
    assert!(has(
        &items,
        "Terminal pane: scroll back (Esc leaves)  Alt+S"
    ));
    assert!(
        !has(&items, "Changes: reload  R"),
        "the tab is the Explorer's"
    );
    assert!(!has(&items, "Editor: save  Ctrl+S"));
}

#[test]
fn the_claude_popover_sets_the_model_and_turns_suggestions_on_and_off() {
    let (mut app, _) = app_in("claude-popover");
    app.open_popover(Popover::Claude);
    let (title, items) = listed(&app);
    assert_eq!(title, "Claude: model and effort are for new tabs");
    assert!(items.contains(&"New terminal tab  Alt+T 1".to_owned()));
    for model in claude::MODELS {
        assert!(items.contains(&format!("{MODEL}{model}")), "{model}");
    }
    assert_eq!(items.last().map(String::as_str), Some(AI_COMPLETE));

    let (first, last) = (claude::MODELS[0], claude::MODELS[claude::MODELS.len() - 1]);
    choose_listed(&mut app, &format!("{MODEL}{last}"));
    assert_eq!(app.claude.model, last);
    assert_eq!(app.servers.config["claude_model"], last);
    assert_eq!(app.is_set(&format!("{MODEL}{last}")), Some(true));
    assert_eq!(app.is_set(&format!("{MODEL}{first}")), Some(false));
    assert!(app.modal.is_some(), "a setting keeps the popover open");

    app.editor.ghost = Some(editor::Ghost {
        doc: 0,
        revision: 0,
        at: editor::Pos::default(),
        text: "stale".into(),
    });
    choose_listed(&mut app, AI_COMPLETE);
    assert!(app.ai_complete);
    assert_eq!(app.servers.config["ai_complete"], true);
    assert_eq!(app.is_set(AI_COMPLETE), Some(true));
    choose_listed(&mut app, AI_COMPLETE);
    assert!(!app.ai_complete);
    assert!(app.editor.ghost.is_none(), "a suggestion shown goes away");
    assert_eq!(app.servers.config["ai_complete"], false);
}

#[test]
fn the_theme_popover_starts_on_the_saved_theme_and_esc_goes_back_to_it() {
    let (mut app, _) = app_in("theme-saved");
    let saved = theme::THEMES[2].0;
    app.servers.config["theme"] = json!(saved);
    app.open_popover(Popover::Theme);
    assert_eq!(picked_index(&app), 2, "on {saved}");
    assert_eq!(
        app.is_set(&format!("{ACCENT}{}", theme::ACCENTS[0].0)),
        Some(true),
        "the first accent until one is chosen"
    );
    app.to_terminal.clear();
    press(&mut app, KeyCode::Down, KeyModifiers::NONE);
    assert_eq!(
        app.to_terminal,
        theme::sequence(theme::THEMES[3].0).unwrap(),
        "the next one on trial"
    );
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert!(app.modal.is_none());
    assert!(
        (app.to_terminal).ends_with(&theme::sequence(saved).unwrap()),
        "back to the saved one"
    );
    assert!(app.themed);
}

#[test]
fn the_kalipso_popover_offers_a_waiting_update_which_asks_first() {
    let (mut app, _) = app_in("kalipso-popover");
    app.open_popover(Popover::Kalipso);
    let (title, items) = listed(&app);
    assert_eq!(title, format!("Kalipso v{}", env!("CARGO_PKG_VERSION")));
    assert_eq!(items, [AUTO_UPDATE]);

    app.update = Some("v9.9.9".into());
    app.open_popover(Popover::Kalipso);
    assert_eq!(listed(&app).1, [AUTO_UPDATE, "Update and reopen: v9.9.9"]);
    choose_listed(&mut app, "Update and reopen: v9.9.9");
    assert_eq!(question(&app), "Kalipso v9.9.9 is out. Update and reopen?");
    assert!(app.update.is_none(), "offered once");
    press(&mut app, KeyCode::Char('n'), KeyModifiers::NONE);
    assert!(app.modal.is_none(), "no means no, and nothing installs");

    app.claude.new_tab(Kind::Shell, None).unwrap();
    app.confirm_update("v9.9.9".into());
    assert_eq!(
        question(&app),
        "Kalipso v9.9.9 is out. Terminal will be closed. Update and reopen?"
    );
}

#[test]
fn an_update_offer_waits_for_an_open_popup_and_a_finished_install_without_one_says_so() {
    let (mut app, _) = app_in("update-waits");
    let idle = |app: &mut App| (0..OFFER_UPDATE_WHEN_IDLE).for_each(|_| app.handle(Event::Tick));
    app.handle(Event::Update("v9.0.0".into()));
    app.modal = Some(Modal::Wait("Busy".into()));
    idle(&mut app);
    assert!(
        matches!(app.modal, Some(Modal::Wait(_))),
        "not over the popup"
    );
    assert_eq!(app.update.as_deref(), Some("v9.0.0"), "still waiting");
    app.modal = None;
    app.handle(Event::Tick);
    assert_eq!(question(&app), "Kalipso v9.0.0 is out. Update and reopen?");

    app.modal = None;
    app.handle(Event::Installed(Ok(())));
    assert_eq!(
        app.message.as_deref(),
        Some("Kalipso is updated. Reopen it to use the new version.")
    );
    assert!(!app.should_quit, "nobody was waiting for it");
}

#[test]
fn the_project_popover_lists_what_to_do_and_more_in_the_kalipso_window() {
    let (mut app, _, _rx) = project_app("rows");
    app.open_popover(Popover::Project);
    let (title, items) = listed(&app);
    assert_eq!(
        title,
        format!("Project: {}", welcome::tilde(&app.root, &home()))
    );
    assert_eq!(
        items,
        [
            SHELL,
            "Open another folder: the welcome  Alt+O",
            NEW_PROJECT,
            CLONE,
            RUN_TASK,
            REVEAL_ROOT,
            COPY_ROOT,
            "New terminal tab  Alt+T 1",
        ]
    );
    app.in_window = true;
    app.open_popover(Popover::Project);
    let (_, items) = listed(&app);
    assert_eq!(items.len(), 10);
    assert_eq!(items[2], "New project tab: the welcome  Ctrl+Shift+T");
    assert_eq!(items[3], "New window: the welcome", "a window has no key");
}

#[test]
fn the_project_popover_copies_the_path_reveals_the_folder_and_knows_the_open_project() {
    let (mut app, _, _rx) = project_app("copy-root");
    let root = app.root.display().to_string();
    project_choose(&mut app, COPY_ROOT);
    assert!(app.modal.is_none());
    assert_eq!(app.clipboard, root);
    assert_eq!(app.message, Some(format!("Copied {root}")));

    project_choose(&mut app, REVEAL_ROOT);
    assert!(app.modal.is_none());
    assert_eq!(app.message, None, "the file manager opened");

    let here = welcome::tilde(&app.root, &home());
    app.apply_setting(&here);
    assert_eq!(app.message.as_deref(), Some("That's the project open now"));
    assert_eq!(app.switch, None);
}

#[test]
fn a_clone_asks_for_a_repository_s_url_and_refuses_one_without_a_name() {
    let (mut app, dir, _rx) = project_app("bad-clone");
    project_choose(&mut app, CLONE);
    assert_eq!(
        prompt(&app),
        (
            format!(
                "Clone a repository into {}/: its URL",
                welcome::tilde(&dir, &home())
            ),
            String::new()
        )
    );
    type_text(&mut app, "git@host:.dots");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(app.modal.is_none());
    assert_eq!(
        app.message.as_deref(),
        Some(r#""git@host:.dots" isn't a repository's URL"#)
    );
    project_choose(&mut app, CLONE);
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(
        app.message.as_deref(),
        Some(r#""" isn't a repository's URL"#)
    );
    assert!(!dir.join(".dots").exists());
}

#[test]
fn alt_o_goes_to_the_welcome_asking_first_when_that_would_lose_something() {
    let (mut app, _) = app_in("alt-o");
    app.set_focus(Focus::Editor);
    app.handle(alt(KeyCode::Char('o')));
    assert_eq!(
        (app.switch.clone(), app.should_quit),
        (Some(None), true),
        "nothing to lose"
    );

    (app.switch, app.should_quit) = (None, false);
    app.handle(alt(KeyCode::Char('t')));
    type_text(&mut app, "x");
    app.handle(alt(KeyCode::Char('o')));
    assert_eq!(
        question(&app),
        "Unsaved files will be lost. Open another folder?"
    );
    press(&mut app, KeyCode::Char('n'), KeyModifiers::NONE);
    assert!(app.modal.is_none() && !app.should_quit && app.switch.is_none());

    app.claude.new_tab(Kind::Shell, None).unwrap();
    app.handle(alt(KeyCode::Char('o')));
    assert_eq!(
        question(&app),
        "Terminal will be closed, unsaved files will be lost. Open another folder?"
    );
    press(&mut app, KeyCode::Char('Y'), KeyModifiers::SHIFT);
    assert_eq!(
        (app.switch.clone(), app.should_quit),
        (Some(None), true),
        "Y is yes too"
    );
}

#[test]
fn ctrl_q_in_the_kalipso_window_with_other_tabs_asks_whether_to_quit_them_all() {
    let (mut app, _) = app_in("quit-tabs");
    let ctrl = KeyModifiers::CONTROL;
    // Outside the window, Ctrl+Shift+W isn't a quit.
    press(&mut app, KeyCode::Char('W'), ctrl | KeyModifiers::SHIFT);
    assert!(app.modal.is_none() && !app.should_quit);

    app.in_window = true;
    app.window_pane = Some(7);
    let record = session::window_file(&app.servers.config_path);
    let root = app.root.clone();
    let write = |unsaved: bool| {
        let tabs = json!([
            {"pane": 3, "root": "/x/tides", "unsaved": unsaved},
            {"pane": 7, "root": root},
            {"pane": 9, "cwd": "/x"},
        ]);
        fs::write(&record, json!([{"active": 1, "tabs": tabs}]).to_string()).unwrap();
    };
    write(false);
    press(&mut app, KeyCode::Char('q'), ctrl);
    assert_eq!(
        listed(&app),
        (
            "Quit".to_owned(),
            vec![
                "Quit app-quit-tabs: this tab".to_owned(),
                "Quit Kalipso: all 3 tabs, to reopen them next time".to_owned(),
            ]
        )
    );
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(app.should_quit, "this tab only, with nothing to lose");

    app.should_quit = false;
    app.to_terminal.clear();
    press(&mut app, KeyCode::Char('q'), ctrl);
    press(&mut app, KeyCode::Down, KeyModifiers::NONE);
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(!app.should_quit, "the window closes them all");
    assert!(
        (app.to_terminal).ends_with(&theme::user_var("KALIPSO_DO", "quit 1")),
        "{:?}",
        app.to_terminal
    );

    write(true);
    press(&mut app, KeyCode::Char('q'), ctrl);
    press(&mut app, KeyCode::Down, KeyModifiers::NONE);
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(
        question(&app),
        "Unsaved files in tides will be lost. Quit Kalipso?"
    );
    app.to_terminal.clear();
    press(&mut app, KeyCode::Char('y'), KeyModifiers::NONE);
    assert_eq!(app.to_terminal, theme::user_var("KALIPSO_DO", "quit 2"));
}

#[test]
fn a_list_moves_by_rows_and_pages_filters_as_typed_and_enter_on_no_match_keeps_it() {
    let (mut app, _) = app_in("pick-keys");
    let items: Vec<String> = (0..25).map(|i| format!("item {i:02}")).collect();
    app.modal = Some(Modal::pick("Pick", items, Then::OpenFile));
    let mut step = |code| {
        press(&mut app, code, KeyModifiers::NONE);
        picked_index(&app)
    };
    assert_eq!(step(KeyCode::Up), 0, "it stops at the first");
    assert_eq!(step(KeyCode::PageDown), 10);
    assert_eq!(step(KeyCode::PageDown), 20);
    assert_eq!(step(KeyCode::PageDown), 24, "and at the last");
    assert_eq!(step(KeyCode::Down), 24);
    assert_eq!(step(KeyCode::PageUp), 14);
    assert_eq!(step(KeyCode::Up), 13);

    let filter = |app: &App| match &app.modal {
        Some(Modal::Pick { filter, shown, .. }) => (filter.clone(), shown.len()),
        _ => panic!("no list is open"),
    };
    type_text(&mut app, "2");
    assert_eq!(filter(&app), ("2".to_owned(), 7), "02, 12 and 20 to 24");
    assert_eq!(picked_index(&app), 0, "from the best match");
    press(&mut app, KeyCode::Char('x'), KeyModifiers::CONTROL);
    press(&mut app, KeyCode::Char('x'), KeyModifiers::ALT);
    assert_eq!(filter(&app).0, "2", "keys with Ctrl or Alt aren't typed");
    press(&mut app, KeyCode::Backspace, KeyModifiers::NONE);
    assert_eq!(filter(&app), (String::new(), 25));

    type_text(&mut app, "zzz");
    assert_eq!(filter(&app).1, 0);
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(app.modal.is_some(), "nothing to choose, so it stays");
    assert!(app.editor.docs.is_empty());
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert!(app.modal.is_none());
}

#[test]
fn a_question_takes_only_y_or_n_and_a_wait_only_esc() {
    let (mut app, _) = app_in("question-keys");
    app.modal = Some(Modal::Confirm {
        title: "Quit?".into(),
        then: Then::Quit,
    });
    for code in [KeyCode::Enter, KeyCode::Char('x'), KeyCode::Down] {
        press(&mut app, code, KeyModifiers::NONE);
        assert!(app.modal.is_some(), "{code:?} doesn't answer");
    }
    press(&mut app, KeyCode::Char('N'), KeyModifiers::SHIFT);
    assert!(app.modal.is_none() && !app.should_quit);

    app.modal = Some(Modal::Wait("Working...".into()));
    for code in [KeyCode::Enter, KeyCode::Char('y'), KeyCode::Char('q')] {
        press(&mut app, code, KeyModifiers::NONE);
        assert!(app.modal.is_some(), "{code:?} doesn't stop the wait");
    }
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert!(app.modal.is_none());
}

#[test]
fn the_new_file_prompt_takes_a_paste_on_one_line_and_esc_or_an_empty_name_make_nothing() {
    let (mut app, dir) = app_in("new-file-prompt");
    type_text(&mut app, "n");
    assert_eq!(prompt(&app), ("New file in /".to_owned(), String::new()));
    app.handle(paste_event("notes\nfrom.txt"));
    assert_eq!(
        prompt(&app).1,
        "notes from.txt",
        "a paste stays on one line"
    );
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    let made = dir.join("notes from.txt");
    assert!(made.is_file());
    assert_eq!(app.focus, Focus::Editor, "and it opens");
    assert_eq!(app.editor.docs[0].path.as_deref(), Some(made.as_path()));

    app.set_focus(Focus::Files);
    type_text(&mut app, "n");
    type_text(&mut app, "draft.txt");
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert!(app.modal.is_none());
    assert!(!dir.join("draft.txt").exists(), "Esc makes nothing");

    type_text(&mut app, "n");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app.message.as_deref(), Some("name is empty"));
}

#[test]
fn the_new_folder_prompt_makes_nested_folders_in_the_selected_one_and_refuses_others() {
    let (mut app, dir) = app_in("new-folder-prompt");
    type_text(&mut app, "N");
    assert_eq!(prompt(&app).0, "New folder in /");
    type_text(&mut app, "docs/api");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(dir.join("docs/api").is_dir());
    assert_eq!(
        app.files.rows[app.files.selected].path,
        dir.join("docs/api"),
        "the tree shows it"
    );

    type_text(&mut app, "N");
    assert_eq!(
        prompt(&app).0,
        "New folder in docs/api/",
        "in the selected one"
    );
    type_text(&mut app, "../x");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(
        app.message.as_deref(),
        Some("use a plain relative name, without .. or a leading /")
    );
    assert!(!dir.join("docs/x").exists());

    press(&mut app, KeyCode::Home, KeyModifiers::NONE);
    type_text(&mut app, "N");
    assert_eq!(prompt(&app).0, "New folder in docs/");
    type_text(&mut app, "api");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app.message.as_deref(), Some("api already exists"));
}

#[test]
fn renaming_to_the_same_name_does_nothing_and_into_a_new_folder_makes_it() {
    let (mut app, dir) = app_in("rename-into");
    fs::write(dir.join("a.txt"), "a").unwrap();
    app.files.refresh();
    type_text(&mut app, "r");
    assert_eq!(
        prompt(&app),
        ("Rename a.txt to".to_owned(), "a.txt".to_owned())
    );
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(app.modal.is_none());
    assert_eq!(app.message, None, "not an error");
    assert!(dir.join("a.txt").is_file());

    type_text(&mut app, "r");
    type_text(&mut app, "sub/b.txt");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(fs::read_to_string(dir.join("sub/b.txt")).unwrap(), "a");
    assert!(!dir.join("a.txt").exists());
    assert_eq!(
        app.files.rows[app.files.selected].path,
        dir.join("sub/b.txt")
    );
}

#[test]
fn deleting_asks_about_a_folder_s_contents_a_file_for_good_and_picked_rows() {
    let (mut app, dir) = app_in("delete-kinds");
    fs::create_dir(dir.join("sub")).unwrap();
    fs::write(dir.join("sub/one.txt"), "").unwrap();
    fs::write(dir.join("sub/two.txt"), "").unwrap();
    fs::write(dir.join("a.txt"), "").unwrap();
    fs::write(dir.join("b.txt"), "").unwrap();
    app.files.refresh();

    select_row(&mut app, "sub");
    press(&mut app, KeyCode::Delete, KeyModifiers::NONE);
    assert_eq!(
        question(&app),
        "Move folder sub and the 2 items inside to the Trash?"
    );
    press(&mut app, KeyCode::Char('n'), KeyModifiers::NONE);
    assert!(dir.join("sub/one.txt").exists());

    select_row(&mut app, "a.txt");
    press(&mut app, KeyCode::Delete, KeyModifiers::SHIFT);
    assert_eq!(question(&app), "Delete a.txt for good? It can't be undone.");
    press(&mut app, KeyCode::Char('y'), KeyModifiers::NONE);
    assert!(!dir.join("a.txt").exists());

    select_row(&mut app, "sub");
    press(&mut app, KeyCode::Char(' '), KeyModifiers::NONE);
    select_row(&mut app, "b.txt");
    press(&mut app, KeyCode::Char(' '), KeyModifiers::NONE);
    press(&mut app, KeyCode::Delete, KeyModifiers::NONE);
    assert_eq!(question(&app), "Move 2 items to the Trash?");
    press(&mut app, KeyCode::Char('y'), KeyModifiers::NONE);
    assert!(!dir.join("sub").exists() && !dir.join("b.txt").exists());
}

#[test]
fn y_copies_a_relative_path_shift_y_an_absolute_one_and_picked_rows_one_per_line() {
    let (mut app, dir) = app_in("copy-paths");
    fs::write(dir.join("a.txt"), "").unwrap();
    fs::write(dir.join("b.txt"), "").unwrap();
    app.files.refresh();
    select_row(&mut app, "a.txt");
    type_text(&mut app, "y");
    assert_eq!(app.clipboard, "a.txt");
    assert_eq!(app.message.as_deref(), Some("Copied a.txt"));
    type_text(&mut app, "Y");
    let absolute = dir.join("a.txt").display().to_string();
    assert_eq!(app.clipboard, absolute);
    assert_eq!(app.message, Some(format!("Copied {absolute}")));

    press(&mut app, KeyCode::Char('a'), KeyModifiers::CONTROL);
    type_text(&mut app, "y");
    assert_eq!(app.clipboard, "a.txt\nb.txt");
    assert_eq!(app.message.as_deref(), Some("Copied a.txt b.txt"));
}

#[test]
fn t_in_the_explorer_opens_a_terminal_in_the_folder_and_o_reveals_it_quietly() {
    let (mut app, dir) = app_in("folder-terminal");
    fs::create_dir(dir.join("sub")).unwrap();
    app.files.refresh();
    select_row(&mut app, "sub");
    type_text(&mut app, "O");
    assert!(app.modal.is_none() && app.message.is_none());
    type_text(&mut app, "t");
    assert_eq!(app.focus, Focus::Claude);
    assert_eq!(app.claude.tabs.len(), 1);
    assert_eq!(app.claude.active_kind(), Some(Kind::Shell));
    wait_for_cwd(&app, &dir.join("sub"));

    app.set_focus(Focus::Files);
    assert!(!app.git_running);
    type_text(&mut app, "R");
    assert!(app.git_running, "R reads git's state again too");
}

#[test]
fn ctrl_g_goes_to_a_line_and_says_when_that_isn_t_a_number() {
    let (mut app, _) = app_editing("go-to-line", "one\ntwo\nthree\n");
    let cursor = |app: &App| app.editor.docs[0].buf.cursor;
    press(&mut app, KeyCode::Char('g'), KeyModifiers::CONTROL);
    assert_eq!(prompt(&app), ("Go to line".to_owned(), String::new()));
    type_text(&mut app, "3");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(cursor(&app), editor::Pos { line: 2, col: 0 });

    press(&mut app, KeyCode::Char('g'), KeyModifiers::CONTROL);
    type_text(&mut app, "x");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app.message.as_deref(), Some("Not a line number: x"));
    assert_eq!(cursor(&app).line, 2, "it stays");

    press(&mut app, KeyCode::Char('g'), KeyModifiers::CONTROL);
    type_text(&mut app, " 1 ");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(cursor(&app).line, 0, "spaces around it are fine");
}

#[test]
fn ctrl_f_starts_from_the_selection_finds_the_next_match_and_says_when_there_is_none() {
    let (mut app, _) = app_editing("find-prompt", "alpha beta\nbeta gamma\n");
    let selection = |app: &App| app.editor.docs[0].buf.selection().map(|(start, _)| start);
    press(&mut app, KeyCode::Char('f'), KeyModifiers::CONTROL);
    assert_eq!(prompt(&app), ("Find".to_owned(), String::new()));
    type_text(&mut app, "beta");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app.editor.find_query, "beta");
    assert_eq!(selection(&app), Some(editor::Pos { line: 0, col: 6 }));

    press(&mut app, KeyCode::Char('f'), KeyModifiers::CONTROL);
    assert_eq!(prompt(&app).1, "beta", "the selected text");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(
        selection(&app),
        Some(editor::Pos { line: 1, col: 0 }),
        "the next one"
    );

    press(&mut app, KeyCode::Char('f'), KeyModifiers::CONTROL);
    type_text(&mut app, "zeta");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app.message.as_deref(), Some("Not found: zeta"));
}

#[test]
fn saving_an_untitled_file_asks_its_name_and_refuses_one_taken_or_outside() {
    let (mut app, dir) = app_in("save-as");
    app.set_focus(Focus::Editor);
    app.handle(alt(KeyCode::Char('t')));
    type_text(&mut app, "hello");
    press(&mut app, KeyCode::Char('s'), KeyModifiers::CONTROL);
    assert_eq!(
        prompt(&app),
        ("Save as (relative to project)".to_owned(), String::new())
    );
    type_text(&mut app, "notes/new.txt");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    let saved = dir.join("notes/new.txt");
    assert_eq!(fs::read_to_string(&saved).unwrap(), "hello");
    let doc = &app.editor.docs[0];
    assert_eq!(doc.path.as_deref(), Some(saved.as_path()));
    assert_eq!(doc.title(), "new.txt", "saved, so clean");

    app.handle(alt(KeyCode::Char('t')));
    type_text(&mut app, "x");
    press(&mut app, KeyCode::Char('s'), KeyModifiers::CONTROL);
    type_text(&mut app, "notes/new.txt");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app.message.as_deref(), Some("notes/new.txt already exists"));
    assert_eq!(fs::read_to_string(&saved).unwrap(), "hello");
    assert_eq!(app.editor.docs[1].path, None);

    press(&mut app, KeyCode::Char('s'), KeyModifiers::CONTROL);
    type_text(&mut app, "../outside-save-as.txt");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(
        app.message.as_deref(),
        Some("use a plain relative name, without .. or a leading /")
    );
    assert!(!dir.parent().unwrap().join("outside-save-as.txt").exists());
}

#[test]
fn saving_over_a_file_changed_on_disk_asks_first() {
    let (mut app, dir) = app_editing("overwrite", "one\n");
    let path = dir.join("a.rs");
    type_text(&mut app, "x");
    fs::write(&path, "changed on disk, and longer\n").unwrap();
    press(&mut app, KeyCode::Char('s'), KeyModifiers::CONTROL);
    assert_eq!(
        question(&app),
        "File changed on disk. Overwrite it with your version?"
    );
    press(&mut app, KeyCode::Char('n'), KeyModifiers::NONE);
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "changed on disk, and longer\n"
    );

    press(&mut app, KeyCode::Char('s'), KeyModifiers::CONTROL);
    assert!(
        matches!(app.modal, Some(Modal::Confirm { .. })),
        "it asks again"
    );
    press(&mut app, KeyCode::Char('y'), KeyModifiers::NONE);
    assert_eq!(fs::read_to_string(&path).unwrap(), "xone\n");
    assert!(!app.editor.docs[0].buf.is_dirty());
}

#[test]
fn closing_a_changed_tab_and_saying_yes_discards_it_and_the_explorer_has_no_tabs_to_close() {
    let (mut app, _) = app_in("discard");
    app.set_focus(Focus::Editor);
    app.handle(alt(KeyCode::Char('t')));
    type_text(&mut app, "x");
    app.handle(alt(KeyCode::Char('w')));
    assert_eq!(question(&app), "Discard unsaved changes in this tab?");
    press(&mut app, KeyCode::Char('y'), KeyModifiers::NONE);
    assert!(app.editor.docs.is_empty());

    app.set_focus(Focus::Files);
    app.handle(alt(KeyCode::Char('t')));
    app.handle(alt(KeyCode::Char('w')));
    assert!(app.editor.docs.is_empty() && app.claude.tabs.is_empty());
    assert!(app.modal.is_none());
}

#[test]
fn alt_shift_keys_rename_only_file_tabs_duplicate_untitled_ones_and_skip_the_explorer() {
    let (mut app, _) = app_in("alt-shift-tabs");
    let alt_shift = |app: &mut App, c| press(app, KeyCode::Char(c), ALT_SHIFT);
    app.set_focus(Focus::Editor);
    alt_shift(&mut app, 'R');
    assert!(app.modal.is_none() && app.message.is_none(), "no tab");

    app.editor.open_view("a diff".into(), "+x\n");
    alt_shift(&mut app, 'R');
    assert_eq!(
        app.message.as_deref(),
        Some("Only a file's tab can be renamed")
    );

    app.editor.new_untitled();
    type_text(&mut app, "draft");
    alt_shift(&mut app, 'D');
    assert_eq!((app.editor.docs.len(), app.editor.active), (3, 2));
    assert_eq!(app.editor.docs[2].buf.text(), "draft", "a copy of its text");
    assert_eq!(app.editor.docs[2].path, None, "untitled too");
    assert_eq!(app.message, None);
    alt_shift(&mut app, 'R');
    assert_eq!(prompt(&app).0, "Save as (relative to project)");
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);

    app.set_focus(Focus::Claude);
    app.claude.new_menu();
    alt_shift(&mut app, 'R');
    assert_eq!(app.message.as_deref(), Some("Pick what the tab runs first"));

    app.set_focus(Focus::Files);
    for c in ['T', 'D', 'R'] {
        alt_shift(&mut app, c);
        assert!(
            app.modal.is_none() && app.message.is_none(),
            "Alt+Shift+{c}"
        );
    }
    assert_eq!(app.editor.docs.len(), 3);
}

#[test]
fn alt_page_keys_cycle_the_editor_s_tabs_and_alt_numbers_past_the_last_do_nothing() {
    let (mut app, dir) = app_in("cycle-editor");
    for name in ["a", "b", "c"] {
        fs::write(dir.join(name), "").unwrap();
        app.open_file(&dir.join(name));
    }
    assert_eq!((app.focus, app.editor.active), (Focus::Editor, 2));
    let mut step = |code| {
        app.handle(alt(code));
        app.editor.active
    };
    assert_eq!(step(KeyCode::PageDown), 0, "round from the last");
    assert_eq!(step(KeyCode::PageUp), 2, "and back");
    assert_eq!(step(KeyCode::Char('1')), 0);
    assert_eq!(step(KeyCode::Char('9')), 0, "no ninth tab");
    assert_eq!(step(KeyCode::Char('3')), 2);
}

#[test]
fn alt_shift_arrows_stop_at_the_narrowest_pane_and_skip_a_hidden_one() {
    let (mut app, _) = app_in("border-min");
    screen_text(&mut app);
    assert_eq!(app.areas.files.width, 25, "140 × 0.18");
    app.focus = Focus::Files;
    for _ in 0..20 {
        press(&mut app, KeyCode::Left, ALT_SHIFT);
        screen_text(&mut app);
    }
    assert_eq!(app.areas.files.width, MIN_PANE_WIDTH);

    press(&mut app, KeyCode::Char('b'), KeyModifiers::CONTROL);
    assert!(app.hide_files);
    assert_eq!(app.focus, Focus::Editor);
    screen_text(&mut app);
    let before = app.files_width;
    press(&mut app, KeyCode::Left, ALT_SHIFT);
    assert_eq!(app.files_width, before, "no border on that side to move");
    assert!(app.hide_files, "and the Explorer stays hidden");
}

#[test]
fn a_click_on_the_explorer_s_tabs_switches_them_and_the_wheel_leaves_the_focus() {
    let (mut app, _) = app_in("left-tab-clicks");
    let changes = find_on_screen(&mut app, "Changes");
    assert_eq!(changes.1, 1, "the Explorer's top row");
    click(&mut app, changes);
    assert_eq!((app.focus, app.left), (Focus::Files, CHANGES));
    // History doesn't fit beside them: the … that stands for it goes there.
    let more = find_on_screen(&mut app, "…");
    assert_eq!(more.1, 1, "after Changes");
    click(&mut app, more);
    assert_eq!(app.left, HISTORY);
    assert!(app.history_running, "it reads the history");

    app.set_focus(Focus::Editor);
    mouse(&mut app, MouseEventKind::ScrollDown, (5, 10));
    assert_eq!(
        app.focus,
        Focus::Editor,
        "scrolling a pane doesn't focus it"
    );
}

#[test]
fn a_key_clears_the_message_releases_are_ignored_and_window_events_are_noted() {
    let (mut app, _) = app_in("events");
    app.message = Some("hi".into());
    press(&mut app, KeyCode::Down, KeyModifiers::NONE);
    assert_eq!(app.message, None);

    let release = KeyEvent::new_with_kind(
        KeyCode::Char('n'),
        KeyModifiers::NONE,
        KeyEventKind::Release,
    );
    app.handle(Event::Input(TermEvent::Key(release)));
    assert!(app.modal.is_none(), "a release isn't a press");

    app.needs_draw = false;
    app.handle(Event::Input(TermEvent::Resize(80, 24)));
    assert!(app.needs_draw);
    app.needs_draw = false;
    app.handle(Event::Frame);
    assert!(app.needs_draw, "a video's new frame");

    app.handle(Event::Input(TermEvent::FocusLost));
    assert!(!app.window_focused);
    app.handle(Event::Input(TermEvent::FocusGained));
    assert!(app.window_focused);

    app.needs_draw = false;
    app.handle(Event::Branch(Some("main".into()), Some((1, 2))));
    assert_eq!(app.branch.as_deref(), Some("main"));
    assert_eq!(app.upstream, Some((1, 2)));
    assert!(app.needs_draw);
    app.needs_draw = false;
    app.handle(Event::Branch(Some("main".into()), Some((1, 2))));
    assert!(!app.needs_draw, "the same again draws nothing");
}

#[test]
fn a_git_action_finishing_closes_the_wait_and_says_how_it_went() {
    let (mut app, _) = app_in("git-done");
    app.modal = Some(Modal::Wait("Committing...".into()));
    app.handle(Event::GitDone(Ok("Made 1 commit.".into())));
    assert!(app.modal.is_none());
    assert_eq!(app.message.as_deref(), Some("Made 1 commit."));
    assert!(app.git_running, "git's state is read again");

    app.modal = Some(Modal::Confirm {
        title: "Another question".into(),
        then: Then::Quit,
    });
    app.handle(Event::GitDone(Err("merge conflict".into())));
    assert_eq!(question(&app), "Another question", "another popup stays");
    assert_eq!(app.message.as_deref(), Some("merge conflict"));
}

#[test]
fn claude_s_commits_and_pull_request_show_first_and_wait_for_other_popups() {
    let (mut app, _) = app_in("plans");
    let plan = |count: usize| changes::Plan {
        commits: (0..count)
            .map(|i| changes::Commit {
                message: format!("feat: part {i}"),
                files: vec![format!("{i}.txt")],
            })
            .collect(),
        left_out: Vec::new(),
    };
    app.modal = Some(Modal::Wait("Claude is writing the commits...".into()));
    app.handle(Event::CommitPlan(Err("Claude isn't installed".into())));
    assert!(app.modal.is_none());
    assert_eq!(app.message.as_deref(), Some("Claude isn't installed"));

    app.modal = Some(Modal::Confirm {
        title: "Busy".into(),
        then: Then::Quit,
    });
    app.handle(Event::CommitPlan(Ok(plan(2))));
    assert_eq!(question(&app), "Busy");
    assert_eq!(
        app.message.as_deref(),
        Some("Claude's commits came while a popup was open. Press c again.")
    );
    assert!(app.editor.docs.is_empty());

    app.modal = None;
    app.handle(Event::CommitPlan(Ok(plan(2))));
    assert_eq!(question(&app), "Make these 2 commits?");
    assert_eq!(app.focus, Focus::Editor);
    let doc = &app.editor.docs[app.editor.active];
    assert_eq!(doc.title(), "commits to make");
    assert_eq!(doc.buf.text(), plan(2).preview());
    press(&mut app, KeyCode::Char('n'), KeyModifiers::NONE);

    let draft = || changes::PrDraft {
        base: "main".into(),
        head: "feat".into(),
        title: "Add parts".into(),
        body: "Two parts.".into(),
    };
    app.handle(Event::PrDraft(Ok(draft())));
    assert_eq!(
        question(&app),
        "Push feat and open this pull request into main?"
    );
    let doc = &app.editor.docs[app.editor.active];
    assert_eq!(doc.title(), "pull request");
    assert_eq!(doc.buf.text(), draft().preview());
    app.handle(Event::PrDraft(Ok(draft())));
    assert_eq!(
        app.message.as_deref(),
        Some("The pull request came while a popup was open. Press P again.")
    );
    press(&mut app, KeyCode::Char('n'), KeyModifiers::NONE);
    app.handle(Event::PrDraft(Err("gh isn't logged in".into())));
    assert_eq!(app.message.as_deref(), Some("gh isn't logged in"));
}

#[test]
fn clones_that_finish_behind_a_popup_and_comparisons_that_fail_or_come_late_are_reported() {
    let (mut app, dir) = app_in("late-results");
    app.modal = Some(Modal::Confirm {
        title: "Busy".into(),
        then: Then::Quit,
    });
    let cloned = dir.join("lib");
    app.handle(Event::Cloned(Ok(cloned.clone())));
    assert_eq!(
        app.message,
        Some(format!("Cloned into {}", welcome::tilde(&cloned, &home())))
    );
    assert_eq!(app.switch, None, "not opened over the popup");
    app.modal = None;
    app.handle(Event::Cloned(Err("no such repository".into())));
    assert_eq!(app.message.as_deref(), Some("no such repository"));

    let comparison = || git::Comparison {
        base: "main".into(),
        head: "side".into(),
        commits: Vec::new(),
        files: Vec::new(),
        counts: HashMap::new(),
    };
    app.message = None;
    let compared = |comparison| Event::Compared {
        base: "main".into(),
        head: "side".into(),
        comparison,
    };
    app.handle(compared(Some(comparison())));
    assert!(app.compare.is_none(), "nobody asked for it");
    app.compare_pending = Some(("main".into(), "side".into()));
    app.handle(compared(None));
    assert_eq!(
        app.message.as_deref(),
        Some("Can't compare side with main.")
    );
    assert!(app.compare_pending.is_none());
    app.compare_pending = Some(("main".into(), "side".into()));
    app.handle(compared(Some(comparison())));
    assert!(app.compare.is_some());
}

#[test]
fn the_changes_tab_says_what_each_action_needs_first() {
    let (mut app, _) = app_in("changes-needs");
    app.left = CHANGES;
    let key = |app: &mut App, c| {
        press(app, KeyCode::Char(c), KeyModifiers::NONE);
        app.message.clone()
    };
    assert_eq!(key(&mut app, 'c').as_deref(), Some("Nothing to commit."));
    assert_eq!(
        key(&mut app, 'P').as_deref(),
        Some("Check out a branch first.")
    );
    app.branch = Some("main".into());
    assert_eq!(
        key(&mut app, 'P').as_deref(),
        Some("There's no other branch to open a pull request into.")
    );
    assert_eq!(
        key(&mut app, 'p').as_deref(),
        Some("Choose a commit to cherry-pick.")
    );
    assert_eq!(
        key(&mut app, 'g').as_deref(),
        Some("Compare branches with b, then choose a file to take.")
    );
    assert_eq!(key(&mut app, 'b'), None);
    assert!(app.modal.is_none(), "no branches to compare outside git");
    key(&mut app, 'r');
    assert!(app.claude.tabs.is_empty(), "nothing to review outside git");

    app.compare = Some(git::Comparison {
        base: "main".into(),
        head: "side".into(),
        commits: Vec::new(),
        files: Vec::new(),
        counts: HashMap::new(),
    });
    assert_eq!(
        key(&mut app, 'c').as_deref(),
        Some("Commits are made from uncommitted changes. Esc goes back to them.")
    );
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert!(app.compare.is_none(), "Esc stops comparing");
}

#[test]
fn the_git_tabs_say_when_there_is_nothing_to_show() {
    let (mut app, _) = app_in("empty-git-tabs");
    app.files_width = 0.3;
    app.left = CHANGES;
    let screen = screen_text(&mut app);
    assert!(screen.contains("Not a git repository."), "{screen}");
    assert!(!screen.contains("c Commit"), "no buttons outside git");

    app.repo = true;
    let screen = screen_text(&mut app);
    for text in [
        "✓ Working tree clean",
        "c Commit  P PR  r Review  b Compare",
        "b compares branches.",
    ] {
        assert!(screen.contains(text), "{text}: {screen}");
    }

    app.left = HISTORY;
    assert!(screen_text(&mut app).contains("No commits yet."));
    app.history_running = true;
    assert!(screen_text(&mut app).contains("Reading history..."));
    app.history_all = false;
    app.branch = Some("main".into());
    assert!(screen_text(&mut app).contains(" Only main  (a shows all)"));
}

#[test]
fn each_explorer_tab_has_its_own_buttons() {
    let (mut app, _) = app_in("tab-buttons");
    app.files_width = 0.6;
    app.hide_claude = true;
    let shows = |app: &mut App, row: &str| {
        let screen = screen_text(app);
        assert!(screen.contains(row), "{row}: {screen}");
    };
    shows(
        &mut app,
        "n File  N Folder  F2 Rename  Del Delete  R Refresh",
    );
    app.repo = true;
    app.left = HISTORY;
    shows(
        &mut app,
        "c Checkout  b Branch  t Tag  p Pick  v Revert  x Reset  r Review  / Find  a All",
    );
    app.left = CHANGES;
    app.compare = Some(git::Comparison {
        base: "main".into(),
        head: "side".into(),
        commits: Vec::new(),
        files: Vec::new(),
        counts: HashMap::new(),
    });
    shows(
        &mut app,
        "p Cherry-pick  g Take file  P PR  r Review  b Compare  Esc Back",
    );
    shows(&mut app, "side → main");
}

#[test]
fn the_history_tab_s_keys_ask_about_the_selected_commit_and_find_others() {
    let (mut app, _) = app_in("history-prompts");
    app.left = HISTORY;
    app.branch = Some("main".into());
    let merge = git::Commit {
        hash: "a".repeat(40),
        short: "aaaaaaa".into(),
        parents: vec!["b".repeat(40), "c".repeat(40)],
        refs: vec![
            Ref::Head(Some("main".into())),
            Ref::Branch("topic".into()),
            Ref::Remote("origin/main".into()),
        ],
        subject: "merge".into(),
        ..git::Commit::default()
    };
    let fix = git::Commit {
        hash: "d".repeat(40),
        short: "ddddddd".into(),
        parents: vec!["e".repeat(40)],
        author: "Grace".into(),
        subject: "Fix the parser".into(),
        ..git::Commit::default()
    };
    app.handle(Event::History(Some(vec![merge, fix])));
    let key = |app: &mut App, c| press(app, KeyCode::Char(c), KeyModifiers::NONE);

    key(&mut app, 'v');
    assert!(matches!(
        &app.modal,
        Some(Modal::Confirm { title, then: Then::Revert { merge: true, .. } })
            if title == "Revert aaaaaaa on main? A new commit undoes it."
    ));
    key(&mut app, 'n');
    key(&mut app, 'x');
    assert_eq!(
        listed(&app),
        (
            "Reset main to aaaaaaa".to_owned(),
            RESETS.map(str::to_owned).to_vec()
        )
    );
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    key(&mut app, 'b');
    assert_eq!(prompt(&app).0, "New branch at aaaaaaa");
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    key(&mut app, 't');
    assert_eq!(prompt(&app).0, "Tag aaaaaaa as");
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    key(&mut app, 'c');
    assert_eq!(
        listed(&app),
        (
            "Check out aaaaaaa".to_owned(),
            ["main", "topic", "origin/main (track)", "aaaaaaa (detached)"]
                .map(str::to_owned)
                .to_vec()
        )
    );
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    key(&mut app, 'y');
    assert_eq!(app.clipboard, "a".repeat(40));
    assert_eq!(app.message, Some(format!("Copied {}.", "a".repeat(40))));

    key(&mut app, 'n');
    assert_eq!(app.history.selected, 0, "nothing to find yet");
    key(&mut app, '/');
    assert_eq!(prompt(&app), ("Find a commit".to_owned(), String::new()));
    type_text(&mut app, "PARSER");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app.history.selected, 1, "case doesn't matter");
    key(&mut app, 'n');
    assert_eq!(app.history.selected, 1, "round to itself, the only one");
    key(&mut app, '/');
    assert_eq!(prompt(&app).1, "PARSER", "what was looked for last");
    type_text(&mut app, "zzz");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app.message.as_deref(), Some("No commit has zzz."));
    assert_eq!(app.history.selected, 1);
    key(&mut app, '/');
    type_text(&mut app, "MAIN");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(
        app.history.selected, 0,
        "a branch's name, found round the end"
    );
}

#[test]
fn the_footer_draws_exactly_what_fits_and_a_message_takes_the_last_buttons_room() {
    let (mut app, _) = app_in("footer-exact");
    let version = version_tag();
    let all = 88 + version.chars().count() as u16;
    assert_eq!(FOOTER_BUTTONS.chars().count(), 88);
    assert_eq!(
        footer_text(&mut app, all, 3),
        format!("{FOOTER_BUTTONS}{version}")
    );
    assert_eq!(app.footer.len(), 11, "ten buttons and the version");

    let but_stats: String = FOOTER_BUTTONS.chars().take(79).collect();
    assert_eq!(
        footer_text(&mut app, all - 1, 3),
        format!("{but_stats}        {version}"),
        "a column short, Stats goes"
    );
    app.message = Some("Saved.".into());
    assert_eq!(
        footer_text(&mut app, all, 3),
        format!("{but_stats} Saved.  {version}"),
        "the message needs Stats' room"
    );
    app.message = None;
    let narrow = footer_text(&mut app, 20, 1);
    assert_eq!(
        narrow,
        format!("{}{version}", " ".repeat(20 - version.chars().count())),
        "only the version fits, and one row is all footer"
    );
    assert_eq!(app.footer.len(), 1);
}

#[test]
fn the_footer_shows_a_clean_branch_whose_click_opens_git_with_its_button_lit() {
    let (mut app, _) = app_in("footer-branch");
    app.repo = true;
    app.branch = Some("main".into());
    let footer = footer_text(&mut app, 140, 40);
    let info = format!(" ⎇ main  ✓ clean{}", version_tag());
    assert!(footer.ends_with(&info), "{footer}");
    let branch = find_on_screen(&mut app, "⎇ main");
    assert_eq!(branch.1, 39);
    click(&mut app, branch);
    assert_eq!(popover_open(&app), Some(Popover::Git));
    assert_eq!(listed(&app).0, "⎇ main · 0 changed");
    // The same size as it opened at, where it sits above the footer.
    let buffer = render(&mut app, 140, 40);
    let footer = row_text(&buffer, 39);
    let style = |text: &str| {
        let column = footer[..footer.find(text).unwrap()].chars().count() as u16;
        buffer[(column, 39)].style()
    };
    assert_eq!(
        style(" Git ▴").fg,
        Some(Color::Black),
        "the open popover's button"
    );
    assert_eq!(style(" Theme ▴").fg, Some(Color::Reset));
}

#[test]
fn the_footer_shows_the_compare_keys_while_the_changes_tab_compares_branches() {
    let (mut app, _) = app_in("compare-hints");
    app.left = CHANGES;
    app.compare = Some(git::Comparison {
        base: "main".into(),
        head: "side".into(),
        commits: Vec::new(),
        files: Vec::new(),
        counts: HashMap::new(),
    });
    let footer = footer_text(&mut app, 220, 30);
    assert!(
        footer.starts_with(&format!("{FOOTER_BUTTONS} {}", files::COMPARE_HINTS)),
        "{footer}"
    );
    app.focus = Focus::Editor;
    assert!(
        !footer_text(&mut app, 220, 30).contains("Enter show"),
        "only in that tab"
    );
}

#[test]
fn the_footer_s_search_and_find_run_in_the_editor_by_their_buttons() {
    let (mut app, _) = app_in("footer-search");
    let search = in_footer(&mut app, " Search ");
    click(&mut app, search);
    assert_eq!(app.focus, Focus::Editor);
    assert_eq!(prompt(&app), ("Search project".to_owned(), String::new()));
    let button = app.anchor.expect("by its button");
    assert_eq!((button.x, button.y), search);
    screen_text(&mut app);
    assert_eq!(app.modal_area.bottom(), search.1, "right above it");
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);

    let find = find_on_screen(&mut app, " Find ");
    click(&mut app, find);
    assert!(app.modal.is_none());
    assert_eq!(
        app.message.as_deref(),
        Some("No files found in this project.")
    );
}

#[test]
fn a_click_outside_a_centered_list_keeps_it_and_the_wheel_moves_a_popover_s_selection() {
    let (mut app, _) = app_in("list-mouse");
    press(&mut app, KeyCode::F(1), KeyModifiers::NONE);
    type_text(&mut app, "zoom");
    screen_text(&mut app);
    click(&mut app, (0, 0));
    assert!(
        matches!(&app.modal, Some(Modal::Pick { filter, .. }) if filter == "zoom"),
        "what was typed stays"
    );
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);

    app.run_command(commands::popover_command(Popover::Layout));
    screen_text(&mut app);
    let inside = (app.modal_area.x + 2, app.modal_area.y + 2);
    let mut wheel = |kind, at| {
        mouse(&mut app, kind, at);
        picked_index(&app)
    };
    assert_eq!(wheel(MouseEventKind::ScrollDown, inside), 1);
    assert_eq!(wheel(MouseEventKind::ScrollUp, inside), 0);
    assert_eq!(wheel(MouseEventKind::ScrollUp, inside), 0, "the first");
    assert_eq!(
        wheel(MouseEventKind::ScrollDown, (0, 0)),
        0,
        "not outside it"
    );
}

#[test]
fn the_layout_popover_s_rows_and_its_show_settings_that_keep_it_open() {
    let (mut app, _) = app_in("layout-rows");
    app.open_popover(Popover::Layout);
    let (title, items) = listed(&app);
    assert_eq!(title, "Layout");
    assert_eq!(
        items,
        [
            "Next tab, on into the next pane  Alt+→",
            "Previous tab, back into the previous pane  Alt+←",
            "Zoom the focused pane  Alt+Z",
            "Terminal pane: split in two, one tab above the other  Alt+-",
            "Show the Explorer  Ctrl+B",
            SHOW_TERMINAL,
            "Layout: default",
            "Layout: wide editor",
            "Layout: wide terminal",
            "Layout: editor and terminal, half each",
            SHOW_HIDDEN,
            SHOW_QUOTES,
        ]
    );
    let explorer = "Show the Explorer  Ctrl+B";
    assert_eq!(app.is_set(explorer), Some(true));
    assert_eq!(app.is_set("Zoom the focused pane  Alt+Z"), Some(false));
    choose_listed(&mut app, explorer);
    assert!(app.hide_files);
    assert_eq!(app.focus, Focus::Editor, "off the hidden pane");
    assert_eq!(app.is_set(explorer), Some(false));
    assert!(app.modal.is_some(), "a setting keeps it open");
    choose_listed(&mut app, explorer);
    assert!(!app.hide_files);
    choose_listed(&mut app, SHOW_TERMINAL);
    assert!(app.hide_claude);
    assert_eq!(app.is_set(SHOW_TERMINAL), Some(false));
    app.zoom = true;
    assert_eq!(app.is_set("Zoom the focused pane  Alt+Z"), Some(true));
    assert_eq!(
        app.is_set("Layout: default"),
        Some(false),
        "no layout while zoomed"
    );
}

#[test]
fn a_layout_s_widths_are_saved_on_the_next_tick() {
    let (mut app, _) = app_in("layout-save");
    app.apply_setting("Layout: wide terminal");
    assert_eq!((app.files_width, app.claude_width), (0.15, 0.6));
    assert!(app.servers.config["panes"].is_null(), "not yet");
    app.handle(Event::Tick);
    assert_eq!(saved_widths(&app.servers.config), (0.15, 0.6));
    let on_disk: Value =
        serde_json::from_str(&fs::read_to_string(&app.servers.config_path).unwrap()).unwrap();
    assert_eq!(saved_widths(&on_disk), (0.15, 0.6));

    app.apply_setting("Layout: editor and terminal, half each");
    assert!(app.hide_files && !app.hide_claude);
    assert_eq!(
        (app.files_width, app.claude_width),
        (0.15, 0.5),
        "the Explorer keeps its width for when it's back"
    );
    assert_eq!(
        app.is_set("Layout: editor and terminal, half each"),
        Some(true)
    );
    assert_eq!(app.is_set("Layout: wide terminal"), Some(false));
}

#[test]
fn right_click_menus_are_titled_by_what_they_act_on() {
    let (mut app, dir) = app_in("menus");
    app.open_popover(Popover::Files);
    let (title, items) = listed(&app);
    assert_eq!(title, "app-menus/", "nothing selected: the project");
    let rows: Vec<String> = [
        "Files: new file",
        "Files: new folder",
        "Files: open the folder in the file manager",
        "Files: open a terminal in the folder",
        "Files: paste",
        "Files: collapse all folders",
    ]
    .into_iter()
    .map(|name| file_menu_row(commands::named(name).unwrap()))
    .collect();
    assert_eq!(items, rows);

    fs::write(dir.join("a.txt"), "").unwrap();
    fs::write(dir.join("b.txt"), "").unwrap();
    app.modal = None;
    app.files.refresh();
    select_row(&mut app, "b.txt");
    app.open_popover(Popover::Files);
    assert_eq!(listed(&app).0, "b.txt");
    app.modal = None;
    press(&mut app, KeyCode::Char('a'), KeyModifiers::CONTROL);
    app.open_popover(Popover::Files);
    let (title, items) = listed(&app);
    assert_eq!(title, "2 selected");
    assert_eq!(items.len(), FILE_MENU.len());

    app.focus = Focus::Editor;
    app.open_popover(Popover::Tab);
    assert_eq!(
        listed(&app),
        (
            "2 Editor tab".to_owned(),
            [
                "New tab  Alt+T",
                "Reopen the tab closed last  Alt+Shift+T",
                "Duplicate  Alt+Shift+D",
                "Rename  Alt+Shift+R",
                "Close  Alt+W",
            ]
            .map(str::to_owned)
            .to_vec()
        )
    );
    app.focus = Focus::Claude;
    app.open_popover(Popover::Tab);
    assert_eq!(listed(&app).0, "3 Terminal tab");
    app.open_popover(Popover::ProjectTab);
    assert_eq!(listed(&app).0, "Project tab", "no tab clicked");
}

#[test]
fn search_results_are_counted_in_their_title_and_wait_for_an_open_popup() {
    let (mut app, _) = app_in("search-results");
    let hit = |path: &str, line, text: &str| search::SearchHit {
        path: path.into(),
        line,
        text: text.into(),
    };
    let done = |hits, more| Event::SearchDone {
        query: "x".into(),
        hits,
        more,
    };
    app.handle(done(
        vec![hit("src/a.rs", 3, "  let x = 1;  "), hit("b.rs", 1, "x\ty")],
        false,
    ));
    assert_eq!(
        listed(&app),
        (
            "2 matches for x".to_owned(),
            vec![
                "src/a.rs:3: let x = 1;".to_owned(),
                "b.rs:1: x y".to_owned()
            ]
        ),
        "trimmed, and tabs as spaces"
    );
    app.modal = None;
    app.handle(done(vec![hit("a.rs", 1, "x")], true));
    assert_eq!(listed(&app).0, "First 1 matches for x", "there are more");

    app.modal = Some(Modal::Confirm {
        title: "Busy".into(),
        then: Then::Quit,
    });
    app.message = Some("Searching for x...".into());
    app.handle(done(vec![hit("a.rs", 1, "x")], false));
    assert_eq!(question(&app), "Busy", "the results don't replace it");
    assert_eq!(app.message, None);

    app.modal = None;
    app.handle(done(Vec::new(), false));
    assert_eq!(app.message.as_deref(), Some("No matches for x."));
    app.finish(Then::OpenMatch("x".into()), "garbage".into());
    assert_eq!(app.message.as_deref(), Some("That match can't be opened"));
}

#[test]
fn alt_f_starts_from_the_selection_or_the_last_search_and_ignores_a_blank_one() {
    let (mut app, _) = app_editing("search-prefill", "find needle here\n");
    let buf = &mut app.editor.docs[0].buf;
    buf.set_cursor(editor::Pos { line: 0, col: 5 }, false);
    buf.set_cursor(editor::Pos { line: 0, col: 11 }, true);
    app.handle(alt(KeyCode::Char('f')));
    assert_eq!(
        prompt(&app),
        ("Search project".to_owned(), "needle".to_owned())
    );
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);

    app.editor.docs[0]
        .buf
        .set_cursor(editor::Pos { line: 0, col: 0 }, false);
    app.handle(alt(KeyCode::Char('f')));
    assert_eq!(prompt(&app).1, "", "nothing searched yet");
    type_text(&mut app, "   ");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app.message, None, "a blank search doesn't run");
    assert_eq!(app.last_search, "");

    app.handle(alt(KeyCode::Char('f')));
    type_text(&mut app, "abc");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app.message.as_deref(), Some("Searching for abc..."));
    app.handle(alt(KeyCode::Char('f')));
    assert_eq!(prompt(&app).1, "abc", "the last search");
}

#[test]
fn a_paste_goes_to_the_editor_a_list_s_filter_and_nowhere_in_a_question() {
    let (mut app, _) = app_editing("paste-routes", "");
    app.handle(paste_event("a\r\nb"));
    assert_eq!(
        app.editor.docs[0].buf.text(),
        "a\nb",
        "Windows line ends too"
    );

    app.modal = Some(Modal::pick(
        "Pick",
        vec!["alpha".into(), "beta".into()],
        Then::OpenFile,
    ));
    press(&mut app, KeyCode::Down, KeyModifiers::NONE);
    app.handle(paste_event("bet"));
    assert!(matches!(
        &app.modal,
        Some(Modal::Pick { filter, shown, selected: 0, .. }) if filter == "bet" && shown == &[1]
    ));

    app.modal = Some(Modal::Confirm {
        title: "Quit?".into(),
        then: Then::Quit,
    });
    app.handle(paste_event("y"));
    assert!(
        app.modal.is_some() && !app.should_quit,
        "a paste isn't a yes"
    );

    app.modal = None;
    app.set_focus(Focus::Files);
    app.handle(paste_event("hello"));
    assert!(app.modal.is_none() && app.message.is_none());
    assert_eq!(
        app.editor.docs[0].buf.text(),
        "a\nb",
        "nothing copied to paste"
    );
}

#[test]
fn ctrl_k_s_popover_takes_a_paste_refuses_an_empty_or_stale_question_and_a_click_outside_closes_it()
{
    let (mut app, _) = app_editing("ask-edges", "one\ntwo\n");
    press(&mut app, KeyCode::Char('k'), KeyModifiers::CONTROL);
    app.handle(paste_event("a\nb"));
    assert_eq!(app.ask.as_ref().unwrap().input.text(), "a b");
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);

    press(&mut app, KeyCode::Char('k'), KeyModifiers::CONTROL);
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    let ask = app.ask.as_ref().expect("still open");
    assert!(ask.busy.is_none() && ask.turns.is_empty(), "nothing asked");

    type_text(&mut app, "why");
    app.editor.docs[0].buf.insert("z");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(app.ask.is_none());
    assert_eq!(
        app.message.as_deref(),
        Some("The file changed. Press Ctrl+K to ask again.")
    );

    press(&mut app, KeyCode::Char('k'), KeyModifiers::CONTROL);
    screen_text(&mut app);
    click(&mut app, (2, 5));
    assert!(app.ask.is_none(), "a click elsewhere puts it away");
    assert_eq!(app.focus, Focus::Files, "and does what it does");
}

#[test]
fn alt_k_says_to_save_an_untitled_file_first_even_from_ctrl_k() {
    let (mut app, _) = app_in("mention-untitled");
    app.set_focus(Focus::Editor);
    app.handle(alt(KeyCode::Char('t')));
    type_text(&mut app, "x");
    app.handle(alt(KeyCode::Char('k')));
    assert_eq!(
        app.message.as_deref(),
        Some("Save this file first, so Claude can read it.")
    );
    press(&mut app, KeyCode::Char('k'), KeyModifiers::CONTROL);
    assert_eq!(app.ask.as_ref().unwrap().place, "untitled ●:1");
    app.handle(alt(KeyCode::Char('k')));
    assert!(app.ask.is_none(), "Alt+K hands it on");
    assert_eq!(
        app.message.as_deref(),
        Some("Save this file first, so Claude can read it.")
    );
    assert!(app.claude.tabs.is_empty(), "no tab for it");
}

#[test]
fn alt_k_mentions_the_file_and_its_lines_or_the_explorer_s_folder_in_claude_s_prompt() {
    let (mut app, dir, events) = app_with_events("mentions");
    fs::create_dir(dir.join("sub")).unwrap();
    fs::write(dir.join("a.rs"), "fn a() {}\nfn b() {}\n").unwrap();
    app.files.refresh();
    app.open_file(&dir.join("a.rs"));
    app.handle(alt(KeyCode::Char('k')));
    assert_eq!(app.focus, Focus::Claude);
    assert_eq!(app.claude.tabs.len(), 1, "Claude Code starts for it");
    pump(&mut app, &events, |app| terminal_shows(app, "@a.rs "));

    app.set_focus(Focus::Editor);
    press(&mut app, KeyCode::Down, KeyModifiers::NONE);
    press(&mut app, KeyCode::End, KeyModifiers::SHIFT);
    app.handle(alt(KeyCode::Char('k')));
    pump(&mut app, &events, |app| terminal_shows(app, "@a.rs#L2 "));

    app.set_focus(Focus::Files);
    select_row(&mut app, "sub");
    app.handle(alt(KeyCode::Char('k')));
    assert_eq!(app.claude.tabs.len(), 1, "into the same tab");
    pump(&mut app, &events, |app| terminal_shows(app, "@sub/ "));
}

#[test]
fn dropped_folders_don_t_open_in_the_editor_and_a_shell_gets_paths_from_its_folder() {
    let (mut app, dir, events) = app_with_events("drop-places");
    fs::create_dir(dir.join("src")).unwrap();
    fs::write(dir.join("src/inner.txt"), "").unwrap();
    let outside = crate::test_support::dir("app-drop-places-outside");
    fs::create_dir(outside.join("pics")).unwrap();
    app.files.refresh();
    app.handle(Event::Input(TermEvent::FocusLost));
    let drop = |app: &mut App, path: &Path| app.handle(paste_event(&path.display().to_string()));

    app.set_focus(Focus::Editor);
    drop(&mut app, &outside.join("pics"));
    assert!(app.editor.docs.is_empty());
    assert_eq!(
        app.message.as_deref(),
        Some("Folders don't open in the Editor")
    );

    app.set_focus(Focus::Files);
    select_row(&mut app, "src");
    drop(&mut app, &dir.join("src/inner.txt"));
    assert_eq!(app.message.as_deref(), Some("Already there"));
    drop(&mut app, &dir.join("src"));
    assert_eq!(
        app.message.as_deref(),
        Some("Already there"),
        "not into itself"
    );
    assert!(app.modal.is_none());

    app.claude.new_shell_in(&dir).unwrap();
    app.set_focus(Focus::Claude);
    wait_for_cwd(&app, &dir);
    drop(&mut app, &dir.join("src/inner.txt"));
    pump(&mut app, &events, |app| {
        terminal_shows(app, "src/inner.txt ")
    });
    assert!(
        !terminal_shows(&app, "@src"),
        "a shell gets the path, not a mention"
    );
}

/// Calls Claude's IDE tool `tool` the way Claude does, and returns the app's reply.
fn call_ide_tool(
    app: &mut App,
    events: &mpsc::Receiver<Event>,
    claude: &mut std::net::TcpStream,
    id: u64,
    tool: &str,
    arguments: Value,
) -> Value {
    let params = json!({"name": tool, "arguments": arguments});
    let call = json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": params});
    ide::tests::send(claude, call);
    app.handle(events.recv_timeout(Duration::from_secs(5)).unwrap());
    loop {
        let reply = ide::tests::receive(claude);
        if reply["id"] == id {
            return reply;
        }
    }
}

/// The JSON a tool result holds as its text.
fn result_json(reply: &Value) -> Value {
    serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
}

#[test]
fn claude_s_ide_tools_see_the_open_files_their_selection_and_problems_and_save_them() {
    let (mut app, dir) = app_in("ide-tools");
    let (a, b) = (dir.join("a.txt"), dir.join("b.txt"));
    fs::write(&a, "one\ntwo\n").unwrap();
    fs::write(&b, "b\n").unwrap();
    let (tx, events) = mpsc::sync_channel(64);
    app.ide = Some(Ide::start(&dir, &dir.join("locks"), tx).unwrap());
    let mut claude = ide::tests::client(&dir.join("locks"));
    claude
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut call = |app: &mut App, id, tool: &str, arguments| {
        call_ide_tool(app, &events, &mut claude, id, tool, arguments)
    };

    let none = call(&mut app, 1, "getCurrentSelection", json!({}));
    assert_eq!(
        result_json(&none),
        json!({"success": false, "message": "No active editor found"})
    );
    let opened = call(&mut app, 2, "openFile", json!({"filePath": "a.txt"}));
    assert_eq!(
        opened["result"]["content"][0]["text"],
        format!("Opened file: {}", a.display())
    );
    assert_eq!(app.editor.docs[0].path.as_deref(), Some(a.as_path()));
    let missing = call(&mut app, 3, "openFile", json!({"filePath": "nope.txt"}));
    let text = missing["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.starts_with("Can't open "), "{text}");

    let editors = call(&mut app, 4, "getOpenEditors", json!({}));
    let uri = lsp::path_to_uri(&a);
    assert_eq!(
        result_json(&editors),
        json!({"tabs": [{"uri": uri, "isActive": true, "label": "a.txt", "isDirty": false}]})
    );
    let folders = result_json(&call(&mut app, 5, "getWorkspaceFolders", json!({})));
    assert_eq!(folders["success"], true);
    assert_eq!(folders["rootPath"], json!(dir));
    assert_eq!(folders["folders"][0]["name"], "app-ide-tools");

    let dirty = |app: &mut App, call: &mut dyn FnMut(&mut App, u64, &str, Value) -> Value, id| {
        result_json(&call(
            app,
            id,
            "checkDocumentDirty",
            json!({"filePath": "a.txt"}),
        ))["isDirty"]
            .clone()
    };
    assert_eq!(dirty(&mut app, &mut call, 6), false);
    app.editor.docs[0].buf.insert("x");
    assert_eq!(dirty(&mut app, &mut call, 7), true);
    let closed = call(
        &mut app,
        8,
        "checkDocumentDirty",
        json!({"filePath": "b.txt"}),
    );
    assert_eq!(
        result_json(&closed),
        json!({"success": false, "message": format!("Document not open: {}", b.display())})
    );
    let saved = call(&mut app, 9, "saveDocument", json!({"filePath": "a.txt"}));
    assert_eq!(
        result_json(&saved),
        json!({"success": true, "filePath": a, "saved": true, "message": "Saved"})
    );
    assert_eq!(fs::read_to_string(&a).unwrap(), "xone\ntwo\n");

    app.editor.diagnostics.insert(
        a.clone(),
        vec![lsp::Diagnostic {
            line: 1,
            severity: 2,
            message: "bad".into(),
        }],
    );
    let at = json!({"line": 1, "character": 0});
    assert_eq!(
        result_json(&call(&mut app, 10, "getDiagnostics", json!({}))),
        json!([{"uri": uri, "diagnostics": [{
            "message": "bad", "severity": "Warning", "range": {"start": at, "end": at},
            "source": "kalipso",
        }]}])
    );
    let elsewhere = call(
        &mut app,
        11,
        "getDiagnostics",
        json!({"uri": "file:///else"}),
    );
    assert_eq!(result_json(&elsewhere), json!([]));

    let buf = &mut app.editor.docs[0].buf;
    buf.set_cursor(editor::Pos { line: 0, col: 0 }, false);
    buf.set_cursor(editor::Pos { line: 0, col: 3 }, true);
    let selection = call(&mut app, 12, "getCurrentSelection", json!({}));
    assert_eq!(
        result_json(&selection),
        json!({
            "text": "xon", "filePath": a, "fileUrl": uri, "success": true,
            "selection": {
                "start": {"line": 0, "character": 0},
                "end": {"line": 0, "character": 3},
                "isEmpty": false,
            },
        })
    );
    let diffs = call(&mut app, 13, "closeAllDiffTabs", json!({}));
    assert_eq!(diffs["result"]["content"][0]["text"], "CLOSED_0_DIFF_TABS");
    let unknown = call(&mut app, 14, "nope", json!({}));
    assert_eq!(
        unknown["error"],
        json!({"code": -32601, "message": "Tool not found: nope"})
    );
}

#[test]
fn a_claude_that_goes_away_or_closes_its_tab_takes_its_proposals_with_it() {
    let (mut app, dir) = app_in("proposals-gone");
    for name in ["a.txt", "b.txt"] {
        fs::write(dir.join(name), "old\n").unwrap();
    }
    let propose = |app: &mut App, client, tab: &str, name: &str| {
        let proposal = Proposal {
            client,
            tab: tab.into(),
            call: json!(client),
        };
        app.editor
            .open_proposal(proposal, &dir.join(name), "old\n", "new\n");
    };
    propose(&mut app, 1, "t1", "a.txt");
    propose(&mut app, 2, "t2", "b.txt");
    app.handle(Event::IdeGone(1));
    let titles: Vec<String> = app.editor.docs.iter().map(Doc::title).collect();
    assert_eq!(titles, ["b.txt (proposed)"]);

    let tool = |tool: &str, input| Event::Ide {
        client: 2,
        call: json!(9),
        tool: tool.into(),
        input,
    };
    app.handle(tool("close_tab", json!({"tab_name": "other"})));
    assert_eq!(app.editor.docs.len(), 1, "another tab's name");
    app.handle(tool("close_tab", json!({"tab_name": "t2"})));
    assert!(app.editor.docs.is_empty());
    app.handle(tool("openFile", json!({"filePath": "a.txt"})));
    assert_eq!(
        app.editor.docs[0].path.as_deref(),
        Some(dir.join("a.txt").as_path())
    );
}

#[test]
fn the_stats_charts_redraw_only_while_their_tab_shows() {
    let (mut app, _) = app_in("stats-redraw");
    app.open_popover(Popover::Stats);
    app.needs_draw = false;
    app.handle(Event::Usage(stats::Usage::default()));
    assert!(!app.needs_draw, "the Repo tab has no charts");
    press(&mut app, KeyCode::Right, KeyModifiers::NONE);
    assert_eq!(app.stats_tab, stats::MACHINE);
    app.needs_draw = false;
    app.handle(Event::Usage(stats::Usage::default()));
    assert!(app.needs_draw);
    app.change_stats_tab(99);
    assert_eq!(app.stats_tab, stats::MACHINE, "no such tab");

    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    app.needs_draw = false;
    app.handle(Event::Usage(stats::Usage::default()));
    assert!(!app.needs_draw, "closed");
    app.handle(Event::Stats(vec![stats::row("Files", 3)]));
    assert_eq!(app.stats, [stats::row("Files", 3)]);
    assert!(app.modal.is_none(), "kept for next time");
}

#[test]
fn dropping_a_project_tab_on_itself_or_nowhere_asks_nothing_of_the_window() {
    let (mut app, _) = app_in("window-drops");
    app.in_window = true;
    app.window_pane = Some(7);
    let tab = |pane, title: &str| session::WindowTab {
        pane,
        title: title.into(),
        agents: [0; 4],
    };
    app.window_tabs = vec![tab(3, "tides"), tab(7, "harbor")];
    app.drop_window_tab(1, Some(1));
    app.drop_window_tab(0, None);
    app.drop_window_tab(5, Some(0));
    app.drop_window_tab(0, Some(9));
    assert_eq!(app.to_terminal, "", "this tab, nowhere, or no such tab");
    app.drop_window_tab(0, Some(0));
    assert_eq!(
        app.to_terminal,
        theme::user_var("KALIPSO_DO", "activate 3 1")
    );
    app.to_terminal.clear();
    app.drop_window_tab(0, Some(1));
    assert_eq!(app.to_terminal, theme::user_var("KALIPSO_DO", "move 3 1 2"));
    let panes: Vec<u64> = app.window_tabs.iter().map(|tab| tab.pane).collect();
    assert_eq!(panes, [7, 3], "moved at once");
}

#[test]
fn a_session_file_that_isn_t_json_is_left_alone() {
    let (mut app, _) = app_in("broken-session");
    let path = session::file(&app.servers.config_path, &app.root);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "{not json").unwrap();
    app.restore_session();
    assert!(app.editor.docs.is_empty() && app.claude.tabs.is_empty());
    assert_eq!(app.message, None);
    assert_eq!(app.session, Value::Null);
}

#[test]
fn alt_z_draws_only_the_focused_pane_with_the_project_s_name_on_it() {
    let (mut app, _) = app_in("zoom-name");
    app.set_focus(Focus::Claude);
    app.handle(alt(KeyCode::Char('z')));
    let rows = screen_rows(&mut app);
    assert!(rows[0].starts_with("╭ 3 Terminal "), "{}", rows[0]);
    assert!(rows[0].contains(" app-zoom-name "), "{}", rows[0]);
    let screen = rows.concat();
    assert!(!screen.contains("1 Explorer") && !screen.contains("2 Editor"));
    app.handle(alt(KeyCode::Char('z')));
    let screen = screen_text(&mut app);
    for title in ["1 Explorer", "2 Editor", "3 Terminal"] {
        assert!(screen.contains(title), "{title}");
    }
}

/// The whole screen as text, `width` by `height`.
fn draw_app(app: &mut App, width: u16, height: u16) -> String {
    let buffer = render(app, width, height);
    let rows: Vec<String> = (0..height).map(|row| row_text(&buffer, row)).collect();
    rows.join("\n")
}

/// The labels of what a start page offers.
fn offered(app: &App, which: usize) -> Vec<String> {
    (app.start_rows(which).into_iter())
        .filter(|row| row.act.is_some())
        .map(|row| row.label)
        .collect()
}

#[test]
fn every_row_of_the_start_pages_runs_something_that_exists() {
    let (mut app, dir) = app_in("start-rows");
    fs::write(dir.join("README.md"), "# Hi\n").unwrap();
    app.status = vec![
        ("M".to_owned(), dir.join("README.md")),
        ("D".to_owned(), dir.join("gone.rs")),
    ];
    for which in [EDITOR_START, TERMINAL_START] {
        let rows = app.start_rows(which);
        assert!(
            rows.iter().filter(|row| row.act.is_none()).count() >= 2,
            "groups"
        );
        for row in rows {
            if let Some(Act::Command(name)) = row.act {
                assert!(commands::named(name).is_some(), "{name}");
            }
        }
        // A tutorial or docs page renamed in the welcome would go missing here.
        let rows = app.start_rows(which);
        let links = rows
            .iter()
            .filter(|row| matches!(row.act, Some(Act::Link(_))));
        assert_eq!(links.count(), 3);
    }
    let editor = offered(&app, EDITOR_START);
    assert!(editor.contains(&"Read the README".to_owned()));
    assert!(
        editor.contains(&"README.md".to_owned()),
        "changed: {editor:?}"
    );
    assert!(!editor.contains(&"gone.rs".to_owned()), "deleted");
    assert!(!editor.contains(&"Reopen the tab closed last".to_owned()));
    app.open_file(&dir.join("README.md"));
    app.editor.close(0);
    assert!(offered(&app, EDITOR_START).contains(&"Reopen the tab closed last".to_owned()));
}

#[test]
fn the_empty_editor_opens_what_is_picked_and_keeps_its_own_keys() {
    let (mut app, dir) = app_in("start-editor");
    fs::write(dir.join("README.md"), "# Hi\n").unwrap();
    app.set_focus(Focus::Editor);
    let screen = draw_app(&mut app, 140, 30);
    assert!(screen.contains("Find a file") && screen.contains("Learn"));
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(matches!(
        app.modal,
        Some(Modal::Pick {
            then: Then::OpenFile,
            ..
        })
    ));
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    for _ in 0..3 {
        press(&mut app, KeyCode::Down, KeyModifiers::NONE);
    }
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app.editor.doc().unwrap().title(), "README.md");
    app.editor.close(0);
    app.handle(alt(KeyCode::Char('t')));
    assert_eq!(app.editor.docs.len(), 1, "Alt+T still makes a file");
}

#[test]
fn the_empty_terminal_pane_starts_what_is_picked_or_its_menu_key() {
    let (mut app, _) = app_in("start-terminal");
    app.set_focus(Focus::Claude);
    draw_app(&mut app, 140, 30); // Starts the first tab.
    app.claude.close_tab();
    let screen = draw_app(&mut app, 140, 30);
    assert!(screen.contains("Another coding agent"), "{screen}");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app.claude.active_kind(), Some(Kind::Shell));
    app.claude.close_tab();
    press(&mut app, KeyCode::Char('2'), KeyModifiers::NONE);
    assert_eq!(app.claude.active_kind(), Some(Kind::Claude));
    app.claude.close_tab();
    press(&mut app, KeyCode::Char('!'), KeyModifiers::NONE);
    assert!(app.claude.tabs.is_empty(), "not a key of the menu");

    // A click on the Editor's page works from here too.
    draw_app(&mut app, 140, 30);
    let mut rows = app.starts[EDITOR_START].rows().iter();
    let new = rows.position(|row| row.label == "New file").unwrap();
    let at = app.starts[EDITOR_START].at(new);
    click(&mut app, (at.x + 3, at.y));
    assert_eq!((app.focus, app.editor.docs.len()), (Focus::Editor, 1));
}

/// Alt+Shift+A, as terminals send it.
fn alt_shift_a() -> Event {
    let modifiers = KeyModifiers::ALT | KeyModifiers::SHIFT;
    Event::Input(TermEvent::Key(KeyEvent::new(KeyCode::Char('A'), modifiers)))
}

#[test]
fn alt_a_shows_the_app_in_a_pane_s_place_and_alt_shift_a_moves_it() {
    let (mut app, _) = app_in("app-view");
    app.set_focus(Focus::Editor);
    app.handle(alt(KeyCode::Char('a')));
    assert!(app.view.covers(Focus::Editor) && app.focus == Focus::Editor);
    let screen = draw_app(&mut app, 140, 30);
    assert!(
        screen.contains(" 2 App ") && screen.contains(" Editor  App  → "),
        "{screen}"
    );
    assert!(
        screen.contains("Go to an address"),
        "the Browser's page: {screen}"
    );
    app.handle(alt(KeyCode::Char('3')));
    assert_eq!(app.view.tab, DESKTOP, "Alt+3 is its third tab");

    app.handle(alt_shift_a());
    assert!(app.view.covers(Focus::Claude) && !app.view.covers(Focus::Editor));
    assert_eq!(app.focus, Focus::Claude);
    let screen = draw_app(&mut app, 140, 30);
    assert!(
        screen.contains(" 3 App ") && screen.contains(" Terminal  App  ← "),
        "{screen}"
    );
    assert!(screen.contains(" 2 Editor "), "the code is back: {screen}");

    // The switcher, on the pane's border: " Terminal " " App " " ← ".
    let (column, row) = find_on_screen(&mut app, " Terminal  App  ← ");
    click(&mut app, (column + 3, row));
    assert!(
        !app.view.shown && app.focus == Focus::Claude,
        "the Terminal pane"
    );
    let screen = draw_app(&mut app, 140, 30);
    assert!(screen.contains(" Terminal  App  ← "), "in place: {screen}");
    click(&mut app, (column + 12, row));
    assert!(app.view.covers(Focus::Claude));
    draw_app(&mut app, 140, 30);
    click(&mut app, (column + 16, row));
    assert!(app.view.covers(Focus::Editor) && app.focus == Focus::Editor);
    app.handle(alt(KeyCode::Char('a')));
    assert!(
        !app.view.shown && app.focus == Focus::Editor,
        "back to the code"
    );
}

#[test]
fn opening_a_file_or_an_agent_brings_back_the_pane_the_app_covers() {
    let (mut app, dir) = app_in("app-uncover");
    fs::write(dir.join("a.txt"), "a\n").unwrap();
    app.set_focus(Focus::Editor);
    app.handle(alt(KeyCode::Char('a')));
    app.open_file(&dir.join("a.txt"));
    assert!(!app.view.shown && app.focus == Focus::Editor);
    assert_eq!(app.editor.doc().unwrap().title(), "a.txt");

    app.handle(alt_shift_a());
    assert!(app.view.covers(Focus::Claude));
    app.handle(alt(KeyCode::Char('t')));
    assert!(app.claude.tabs.is_empty(), "no tab opens behind the App");
    app.finish(Then::RunTask, "true".into());
    assert!(!app.view.shown && app.focus == Focus::Claude);
    assert_eq!(app.claude.tabs.len(), 1);
}

#[test]
fn the_desktop_tab_runs_a_typed_command_and_remembers_it_for_next_time() {
    let (mut app, dir, events) = app_with_events("app-desktop");
    app.set_focus(Focus::Editor);
    app.handle(alt(KeyCode::Char('a')));
    app.handle(alt(KeyCode::Char('3')));
    let screen = draw_app(&mut app, 140, 30);
    assert!(screen.contains("Run a command…"), "{screen}");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(prompt(&app).0, "Run, in the project's folder");
    type_text(&mut app, "echo hi-$((40+2))");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(app.view.screen.is_some());
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let screen = draw_app(&mut app, 140, 30);
        if screen.contains("hi-42") {
            break;
        }
        assert!(Instant::now() < deadline, "{screen}");
        if let Ok(event) = events.recv_timeout(Duration::from_millis(100)) {
            app.handle(event);
        }
    }

    // Its command, in the toolbar, is changed in a popup.
    let at = find_on_screen(&mut app, "echo hi-$((40+2))");
    click(&mut app, at);
    assert_eq!(prompt(&app).1, "echo hi-$((40+2))");
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);

    // Alt+W ends it, and its page offers it again, here and in the project next time.
    app.handle(alt(KeyCode::Char('w')));
    assert!(app.view.screen.is_none());
    let rows = app.view.rows(DESKTOP);
    assert!(
        rows.iter()
            .any(|row| row.label == "Run again: echo hi-$((40+2))")
    );
    app.handle(Event::Tick);
    let (tx, _rx) = mpsc::sync_channel(8);
    let mut again = App::new(dir.clone(), tx.clone());
    again.servers = Servers::with_config(dir.clone(), tx, app.servers.config_path.clone());
    again.restore_session();
    assert!(again.view.covers(Focus::Editor));
    assert_eq!(again.view.tab, DESKTOP);
    assert_eq!(again.view.command, "echo hi-$((40+2))");
    assert!(again.view.screen.is_none(), "nothing runs until asked");
}
