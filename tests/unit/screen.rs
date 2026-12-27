//! Unit tests for `src/panes/screen.rs`. Compiled as its `tests` module through the `#[path]`
//! there, so they reach private items.

use super::*;

use std::sync::mpsc::{Receiver, sync_channel};
use std::time::Instant;

use ratatui::Terminal;
use ratatui::backend::TestBackend;

#[test]
fn the_cookie_is_for_any_display_and_only_programs_windows_count() {
    let entry = xauth_entry(&[7; 16]);
    let mut expected = vec![0xff, 0xff, 0, 0, 0, 0, 0, 18];
    expected.extend(b"MIT-MAGIC-COOKIE-1");
    expected.extend([0, 16]);
    expected.extend([7; 16]);
    assert_eq!(entry, expected);
    assert_eq!(windows_in(b"719\n2097153\n4194305\n"), [2097153, 4194305]);
    assert!(windows_in(b"").is_empty());
}

#[test]
fn the_display_is_at_least_as_wide_as_a_desktop_in_the_pane_s_shape() {
    assert_eq!(display_size((800, 400)), (1024, 512));
    assert_eq!(display_size((1600, 1000)), (1600, 1000));
    assert_eq!(display_size((0, 0)), (1280, 800));
    assert_eq!(fit_size((1024, 512), (800, 800)), (800, 400));
    assert_eq!(
        fit_size((1024, 512), (2000, 2000)),
        (1024, 512),
        "never larger"
    );
}

#[test]
fn keys_are_told_to_xdotool_by_their_names_or_code_points() {
    let key = |code, modifiers| xdotool_key(KeyEvent::new(code, modifiers)).unwrap();
    assert_eq!(key(KeyCode::Char('é'), KeyModifiers::NONE), "key U00E9");
    assert_eq!(key(KeyCode::Char('"'), KeyModifiers::NONE), "key U0022");
    assert_eq!(key(KeyCode::Char('A'), KeyModifiers::SHIFT), "key U0041");
    assert_eq!(key(KeyCode::Char('s'), KeyModifiers::CONTROL), "key ctrl+s");
    assert_eq!(
        key(
            KeyCode::Char('Z'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT
        ),
        "key ctrl+shift+z"
    );
    assert_eq!(key(KeyCode::Enter, KeyModifiers::NONE), "key Return");
    assert_eq!(key(KeyCode::BackTab, KeyModifiers::SHIFT), "key shift+Tab");
    assert_eq!(key(KeyCode::PageDown, KeyModifiers::ALT), "key alt+Next");
    assert_eq!(
        xdotool_key(KeyEvent::new(KeyCode::Null, KeyModifiers::NONE)),
        None
    );
}

/// Feeds the screen its program's output until `done`, drawing it. Fails after 15 s.
fn pump(screen: &mut Screen, rx: &Receiver<Event>, done: impl Fn(&Screen) -> bool) {
    let mut terminal = Terminal::new(TestBackend::new(60, 12)).unwrap();
    let end = Instant::now() + Duration::from_secs(15);
    while !done(screen) {
        assert!(Instant::now() < end, "timed out: {}", screen.contents());
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(Event::PtyOutput { id, bytes }) if id == screen.term_id() => screen.feed(&bytes),
            Ok(Event::PtyExit { id }) if id == screen.term_id() => screen.on_exit(),
            Ok(Event::Live { id, message }) => screen.on_message(id, &message),
            _ => {}
        }
        let area = Rect::new(0, 0, 60, 12);
        terminal
            .draw(|frame| screen.draw(frame, area, true, false))
            .unwrap();
    }
}

#[test]
fn a_command_runs_in_the_project_and_can_run_again() {
    let dir = crate::test_support::dir("screen-command");
    let (tx, rx) = sync_channel(64);
    // The folder by its name: its whole path can be wider than the screen, as on macOS.
    let command = "basename \"$PWD\"; echo done";
    let mut screen = Screen::run(command, &dir, (600, 240), tx, false).unwrap();
    pump(&mut screen, &rx, |screen| screen.ended);
    let text = screen.contents();
    assert!(
        text.lines().any(|line| line.trim() == "screen-command"),
        "{text}"
    );
    assert!(text.contains("done"), "{text}");
    let tools = screen.toolbar(true);
    assert_eq!(tools.left[0].button, Button::Again);
    assert_eq!(tools.middle.label, command);
    assert!(tools.right.is_empty(), "no window");
    screen.press(Button::Again);
    assert!(!screen.ended);
    screen.press(Button::Address);
    assert_eq!(screen.next_ask(), Some(Ask::Command(command.into())));
}

/// A real window on a hidden display: it shows, as big as the display, and takes typing. Skips
/// without Xvfb, xdotool, ffmpeg or Python's tkinter.
#[test]
fn a_window_on_the_hidden_display_shows_and_takes_keys() {
    let tk = std::process::Command::new("python3")
        .args(["-c", "import tkinter"])
        .status();
    if !can_show_windows() || !tk.is_ok_and(|status| status.success()) {
        return eprintln!("skipped: no Xvfb, xdotool, ffmpeg or tkinter");
    }
    let dir = crate::test_support::dir("screen-window");
    let program = "import tkinter as t\nr = t.Tk()\ne = t.Entry(r)\ne.pack()\ne.focus_force()\n\
                   def out(*_): print('typed', e.get(), flush=True)\n\
                   r.bind('<Return>', out)\nr.mainloop()\n";
    std::fs::write(dir.join("window.py"), program).unwrap();
    let (tx, rx) = sync_channel(64);
    let mut screen = Screen::run("python3 window.py", &dir, (600, 240), tx, true).unwrap();
    pump(&mut screen, &rx, |screen| screen.shows_picture());
    assert!(screen.toolbar(true).right[0].on, "Window is lit");
    for c in "hé y".chars() {
        screen.key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE), "");
    }
    screen.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), "");
    screen.press(Button::Output);
    pump(&mut screen, &rx, |screen| {
        screen.contents().contains("typed hé y")
    });
    drop(screen); // Ends the program and its display.
}
