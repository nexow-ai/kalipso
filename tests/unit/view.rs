//! Unit tests for `src/panes/view.rs`. Compiled as its `tests` module through the `#[path]` there,
//! so they reach private items.

use super::*;

use std::net::TcpListener;
use std::sync::mpsc::sync_channel;

use ratatui::Terminal;
use ratatui::backend::TestBackend;

fn view(name: &str) -> (AppView, PathBuf) {
    let dir = crate::test_support::dir(&format!("view-{name}"));
    let (tx, _) = sync_channel(8);
    (AppView::new(dir.clone(), tx), dir)
}

fn screen(view: &mut AppView, pane: Focus, width: u16, height: u16) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    let area = Rect::new(0, 0, width, height);
    terminal
        .draw(|frame| {
            frame.render_widget(ratatui::widgets::Block::bordered(), area);
            let inner = Rect::new(1, 1, width - 2, height - 2);
            let rows = view.rows(view.tab);
            view.draw(frame, inner, true, false, rows);
            view.draw_switch(frame, area, pane, 10);
        })
        .unwrap();
    let buffer = terminal.backend().buffer();
    (0..height)
        .map(|y| (0..width).map(|x| buffer[(x, y)].symbol()).collect())
        .collect()
}

#[test]
fn dev_servers_are_found_in_what_the_terminals_show() {
    let text = "  VITE v5  ready\n  ➜  Local:   http://localhost:5173/\n  ➜  Network: http://0.0.0.0:5173/\n\
                Listening on http://127.0.0.1:8000/api, and https://example.com:443 too\n\
                (http://[::]:3000).";
    assert_eq!(
        servers_in(text),
        [
            "http://localhost:5173",
            "http://127.0.0.1:8000/api",
            "http://localhost:3000"
        ]
    );
    let tasks = ["npm run build", "npm run start", "npm run dev"].map(str::to_owned);
    assert_eq!(dev_task(&tasks).unwrap(), "npm run dev", "dev before start");
    assert_eq!(dev_task(&tasks[..1]), None);
}

#[test]
fn a_server_shows_while_it_listens_and_one_started_from_here_opens() {
    let (mut view, _) = view("servers");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://localhost:{}", listener.local_addr().unwrap().port());
    assert_eq!(view.update_servers(&format!("at {address}/")), None);
    assert_eq!(view.servers, [address.as_str()]);
    assert_eq!(view.update_servers(""), None, "remembered");
    assert_eq!(view.servers, [address.as_str()]);
    // One that stopped: nothing listens on port 47, which only root could take, where a port
    // just let go could be taken by another test at once.
    view.servers.push("http://localhost:47".into());
    view.update_servers("and http://localhost:47/");
    assert_eq!(view.servers, [address.as_str()], "stopped");

    // Another port: the first is still open, so the two can't be the same.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://localhost:{}", listener.local_addr().unwrap().port());
    view.awaiting = true;
    assert_eq!(view.update_servers(&address), Some(address.clone()));
    assert!(!view.awaiting, "once");
}

#[test]
fn each_tab_starts_on_what_it_can_open() {
    let (mut view, dir) = view("rows");
    std::fs::write(dir.join("index.html"), "<p>hi</p>").unwrap();
    view.tasks = vec!["npm run dev".into(), "cargo test".into()];
    let labels = |view: &AppView, tab| -> Vec<String> {
        (view.rows(tab).into_iter())
            .filter(|row| row.act.is_some())
            .map(|row| row.label)
            .collect()
    };
    let browser = labels(&view, BROWSER);
    assert!(browser.contains(&"Start the dev server: npm run dev".to_owned()));
    assert!(browser.contains(&"index.html".to_owned()));
    assert!(browser.contains(&"Go to an address…".to_owned()));
    view.servers = vec!["http://localhost:5173".into()];
    view.address = "http://localhost:3000".into();
    let browser = labels(&view, BROWSER);
    assert_eq!(browser[0], "http://localhost:5173");
    assert!(
        !browser
            .iter()
            .any(|row| row.starts_with("Start the dev server"))
    );
    assert!(browser.contains(&"Open http://localhost:3000 again".to_owned()));

    assert!(labels(&view, MOBILE).contains(&"Looking for phones…".to_owned()));
    view.devices = Some(Devices {
        sdk: Some(dir.clone()),
        running: vec![("emulator-5554".into(), "onelove".into())],
        emulators: vec!["tablet".into()],
        simulators: Vec::new(),
    });
    let mobile = labels(&view, MOBILE);
    assert!(mobile.contains(&"onelove".to_owned()) && mobile.contains(&"Start tablet".to_owned()));
    view.devices = Some(Devices::default());
    assert!(
        labels(&view, MOBILE)
            .iter()
            .any(|row| row.starts_with("No Android SDK"))
    );

    view.command = "make run".into();
    let desktop = labels(&view, DESKTOP);
    assert_eq!(
        desktop[..3],
        ["Run again: make run", "npm run dev", "cargo test"]
    );
    for tab in 0..TABS.len() {
        for row in view.rows(tab) {
            if let Some(Act::Command(name)) = row.act {
                assert!(crate::ui::commands::named(name).is_some(), "{name}");
            }
        }
    }
}

#[test]
fn the_switcher_sits_on_its_pane_s_border_and_says_what_shows() {
    let (mut view, _) = view("switch");
    let rows = screen(&mut view, Focus::Editor, 60, 12);
    assert!(rows[0].ends_with(" Editor  App  → ─┐"), "{}", rows[0]);
    assert_eq!(view.switch_at(48, 0), Some(Switch::Code));
    view.show();
    let rows = screen(&mut view, Focus::Editor, 60, 12);
    assert!(rows[0].ends_with(" Editor  App  → ─┐"), "{}", rows[0]);
    assert!(
        rows[1].contains(" Browser  Mobile  Desktop "),
        "{}",
        rows[1]
    );
    assert_eq!(view.switch_at(57, 0), Some(Switch::Move));
    assert_eq!(view.switch_at(58, 0), None, "the border");
    // Only on the pane it takes.
    let rows = screen(&mut view, Focus::Claude, 60, 12);
    assert!(!rows[0].contains("App"));
    assert_eq!(view.switch_at(57, 0), None);
    view.side = Focus::Claude;
    let rows = screen(&mut view, Focus::Claude, 60, 12);
    assert!(rows[0].ends_with(" Terminal  App  ← ─┐"), "{}", rows[0]);
    // Too narrow, it isn't drawn.
    screen(&mut view, Focus::Claude, 25, 12);
    assert_eq!(view.switch_at(20, 0), None);
}

#[test]
fn a_click_on_a_tab_switches_and_the_start_page_runs_its_rows() {
    let (mut view, _) = view("clicks");
    view.show();
    screen(&mut view, Focus::Editor, 70, 16);
    let click = |view: &mut AppView, column, row| {
        let mouse = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column,
            row,
            modifiers: crossterm::event::KeyModifiers::NONE,
        };
        view.mouse(mouse, None)
    };
    assert_eq!(click(&mut view, 20, 1), None);
    assert_eq!(view.tab, DESKTOP);
    let rows = screen(&mut view, Focus::Editor, 70, 16);
    let at = rows
        .iter()
        .position(|row| row.contains("Run a command"))
        .unwrap();
    let column = rows[at].find("Run a command").unwrap() as u16;
    assert_eq!(
        click(&mut view, column, at as u16),
        Some(Act::App(Go::RunTyped))
    );
    let enter = KeyEvent::new(
        crossterm::event::KeyCode::Enter,
        crossterm::event::KeyModifiers::NONE,
    );
    assert_eq!(
        view.key(enter, ""),
        Some(Act::App(Go::RunTyped)),
        "still picked"
    );
}

#[test]
fn what_was_open_is_saved_and_offered_again_but_not_started() {
    let (mut view, _) = view("saved");
    view.show();
    view.side = Focus::Claude;
    view.set_tab(DESKTOP);
    view.address = "http://localhost:5173".into();
    view.command = "make run".into();
    (view.size, view.turned) = (2, true);
    let saved = view.saved();
    let (mut again, _) = super::tests::view("saved-again");
    again.restore(&saved);
    assert_eq!(
        (again.shown, again.side, again.tab, again.size, again.turned),
        (true, Focus::Claude, DESKTOP, 2, true)
    );
    assert_eq!(
        (again.address.as_str(), again.command.as_str()),
        ("http://localhost:5173", "make run")
    );
    assert!(!(0..TABS.len()).any(|tab| again.running(tab)));
    let mut none = super::tests::view("saved-none").0;
    none.restore(&Value::Null);
    assert_eq!(
        (none.shown, none.side, none.tab),
        (false, Focus::Editor, BROWSER)
    );
}

#[test]
fn a_page_s_text_is_drawn_plain_and_long_text_is_cut() {
    assert_eq!(plain("\x1b[31mred\x07\n"), "[31mred");
    assert_eq!(cut("http://localhost:5173/a", 10), "http://lo…");
    assert_eq!(cut("short", 10), "short");
}
