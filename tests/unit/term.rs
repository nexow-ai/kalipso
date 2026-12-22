//! Unit tests for `src/panes/term.rs`. Compiled as its `tests` module through the `#[path]` there, so
//! they reach private items.

use super::*;
use std::time::{Duration, Instant};

#[test]
fn every_kind_has_a_menu_key_and_its_own_saved_name() {
    assert!(Kind::all().count() <= MENU_KEYS.len());
    let mut names: Vec<&str> = Kind::all().map(Kind::name).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), Kind::all().count(), "{names:?}");
}

fn key(code: KeyCode, modifiers: KeyModifiers) -> Vec<u8> {
    key_to_bytes(KeyEvent::new(code, modifiers), false)
}

#[test]
fn keys_map_to_the_bytes_a_terminal_sends() {
    const NONE: KeyModifiers = KeyModifiers::NONE;
    const CTRL: KeyModifiers = KeyModifiers::CONTROL;
    const ALT: KeyModifiers = KeyModifiers::ALT;
    const SHIFT: KeyModifiers = KeyModifiers::SHIFT;
    assert_eq!(key(KeyCode::Char('a'), NONE), b"a");
    assert_eq!(key(KeyCode::Char('é'), NONE), "é".as_bytes());
    assert_eq!(key(KeyCode::Char('c'), CTRL), [3]);
    assert_eq!(key(KeyCode::Char('w'), CTRL), [0x17]);
    assert_eq!(key(KeyCode::Char('C'), CTRL), [3]);
    assert_eq!(key(KeyCode::Char(' '), CTRL), [0]);
    assert_eq!(key(KeyCode::Char('b'), ALT), b"\x1bb");
    assert_eq!(key(KeyCode::Enter, NONE), b"\r");
    assert_eq!(
        key(KeyCode::Enter, SHIFT),
        b"\x1b\r",
        "a new line in Claude Code"
    );
    assert_eq!(key(KeyCode::Backspace, NONE), [0x7f]);
    assert_eq!(key(KeyCode::Backspace, ALT), b"\x1b\x7f");
    assert_eq!(key(KeyCode::Esc, NONE), [0x1b]);
    assert_eq!(key(KeyCode::Up, NONE), b"\x1b[A");
    assert_eq!(key(KeyCode::Left, CTRL), b"\x1b[1;5D");
    assert_eq!(key(KeyCode::Right, SHIFT), b"\x1b[1;2C");
    assert_eq!(key(KeyCode::Delete, NONE), b"\x1b[3~");
    // Words, as Claude Code and the shells delete them.
    assert_eq!(key(KeyCode::Backspace, CTRL), [0x17]);
    assert_eq!(key(KeyCode::Delete, CTRL), b"\x1bd");
    assert_eq!(key(KeyCode::Delete, SHIFT), b"\x1b[3;2~");
    assert_eq!(key(KeyCode::PageUp, SHIFT), b"\x1b[5;2~");
    assert_eq!(key(KeyCode::F(1), NONE), b"\x1bOP");
    assert_eq!(key(KeyCode::F(5), NONE), b"\x1b[15~");
    assert_eq!(key(KeyCode::F(12), NONE), b"\x1b[24~");
    assert_eq!(
        key_to_bytes(KeyEvent::new(KeyCode::Up, NONE), true),
        b"\x1bOA"
    );
}

fn parser() -> vt100::Parser<Hooks> {
    vt100::Parser::new_with_callbacks(24, 80, 0, Hooks::default())
}

#[test]
fn terminal_queries_get_answers_even_when_split_across_reads() {
    let mut p = parser();
    p.process(b"\x1b[3;7H\x1b[");
    p.process(b"6n");
    assert_eq!(p.callbacks().reply, b"\x1b[3;7R");

    let mut p = parser();
    p.process(b"\x1b[c\x1b[>c\x1b[5n");
    assert_eq!(p.callbacks().reply, b"\x1b[?62;22c\x1b[>1;10;0c\x1b[0n");
}

#[test]
fn window_titles_are_stripped_of_control_characters() {
    let mut p = parser();
    p.process(b"\x1b]2;hello\x07");
    assert_eq!(p.callbacks().title.as_deref(), Some("hello"));
}

#[test]
fn the_launch_script_turns_the_install_question_on_and_off() {
    let mut p = parser();
    p.process(b"\x1b]kalipso-install;on\x07");
    assert!(p.callbacks().asks_install);
    p.process(b"\x1b]kalipso-install;off\x07");
    assert!(!p.callbacks().asks_install);
    p.process(b"\x1b]9;on\x07");
    assert!(!p.callbacks().asks_install, "only its own sequence");
}

#[test]
fn a_click_on_install_runs_the_installer() {
    static FAKE: crate::agents::claude::Agent = crate::agents::claude::Agent {
        label: "Fake",
        program: "kalipso-fake-agent",
        install: "mkdir -p \"$HOME/.local/bin\" && printf '#!/bin/sh\\necho fake agent $((40+2)); sleep 5\\n' >\"$HOME/.local/bin/kalipso-fake-agent\" && chmod +x \"$HOME/.local/bin/kalipso-fake-agent\"",
        args: &[],
        resume: &[],
    };
    let home = crate::test_support::dir("term-install");
    let env = [("HOME", home.to_str().unwrap()), ("PATH", "/usr/bin:/bin")]
        .map(|(key, value)| (key.to_owned(), value.to_owned()));
    let command = crate::agents::claude::agent(&FAKE, &home, &env, false);
    let (tx, rx) = mpsc::sync_channel(256);
    let mut term = spawn(command, Kind::Agent(&FAKE), 1, (24, 80), tx).unwrap();
    let read_until = |term: &mut Term, done: &dyn Fn(&Term) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done(term) && Instant::now() < deadline {
            if let Ok(Event::PtyOutput { bytes, .. }) = rx.recv_timeout(Duration::from_millis(100))
            {
                term.feed(&bytes);
            }
        }
        done(term)
    };
    let asks = |term: &Term| term.parser.callbacks().asks_install;
    assert!(read_until(&mut term, &asks), "{}", term.contents());

    let mut screen = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
    screen
        .draw(|frame| term.draw(frame, frame.area(), true, false))
        .unwrap();
    let button = term.install.expect("the button is drawn");
    let row: String = (0..80)
        .map(|x| screen.backend().buffer()[(x, button.y)].symbol().to_owned())
        .collect();
    assert!(row.contains(" Install Fake "), "{row}");
    assert!(
        !term.click_install(0, 0),
        "a click elsewhere doesn't answer"
    );
    assert!(term.click_install(button.x + 2, button.y));
    let runs = |term: &Term| term.contents().contains("fake agent 42");
    assert!(read_until(&mut term, &runs), "{}", term.contents());
    assert!(!asks(&term), "the question is over");
}

/// Spawns the real shell and reads until `wanted` is on screen.
fn wait_for(terms: &mut Terminals, rx: &mpsc::Receiver<Event>, wanted: &str) -> bool {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(Event::PtyOutput { id, bytes }) => terms.on_output(id, &bytes),
            Ok(Event::PtyExit { id }) => terms.on_exit(id),
            _ => {}
        }
        if let Some(Tab::Run(term)) = terms.tabs.first()
            && term.parser.screen().contents().contains(wanted)
        {
            return true;
        }
    }
    false
}

fn type_line(terms: &mut Terminals, text: &str) {
    for c in text.chars() {
        terms
            .on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE))
            .unwrap();
    }
    terms
        .on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
        .unwrap();
}

#[test]
fn a_real_program_runs_commands_and_exiting_closes_the_tab() {
    let (tx, rx) = mpsc::sync_channel(64);
    let mut terms = Terminals::new(std::env::temp_dir(), tx);
    terms.new_tab(Kind::Shell, None).unwrap();
    type_line(&mut terms, "echo $((40+2))");
    assert!(
        wait_for(&mut terms, &rx, "42"),
        "command output should reach the screen"
    );

    terms.tabs[0].term().resize(10, 40);
    type_line(&mut terms, "stty size");
    assert!(
        wait_for(&mut terms, &rx, "10 40"),
        "the shell should see the new size"
    );

    type_line(&mut terms, "exit");
    let deadline = Instant::now() + Duration::from_secs(10);
    while !terms.tabs.is_empty() && Instant::now() < deadline {
        if let Ok(Event::PtyExit { id }) = rx.recv_timeout(Duration::from_millis(100)) {
            terms.on_exit(id);
        }
    }
    assert!(terms.tabs.is_empty(), "shell exit should close its tab");
}

#[test]
fn pasted_text_cannot_break_out_of_bracketed_paste() {
    let (tx, _rx) = mpsc::sync_channel(64);
    let (input, sent) = mpsc::channel();
    let mut terms = Terminals::new(std::env::temp_dir(), tx);
    terms.tabs.push(Tab::Run(Box::new(fake_term(input))));
    terms.tabs[0].term().parser.process(b"\x1b[?2004h");
    terms.paste("safe\x1b[201~rm -rf /\nnext");
    let bytes = sent.try_recv().unwrap();
    assert_eq!(bytes, b"\x1b[200~safe[201~rm -rf /\rnext\x1b[201~");
}

fn fake_term(input: Sender<Vec<u8>>) -> Term {
    let pair = native_pty_system().openpty(PtySize::default()).unwrap();
    let child = pair
        .slave
        .spawn_command(CommandBuilder::new("true"))
        .unwrap();
    Term {
        id: 1,
        kind: Kind::Claude,
        number: 1,
        parser: vt100::Parser::new_with_callbacks(24, 80, 100, Hooks::default()),
        input,
        master: pair.master,
        child,
        size: (24, 80),
        origin: (0, 0),
        session: None,
        name: None,
        install: None,
        last_key: None,
        last_output: Instant::now(),
        burst: None,
        guess: Status::Idle,
        interrupted: None,
    }
}

#[test]
fn agents_hear_that_status_reports_are_taken_before_the_device_attributes() {
    let mut p = parser();
    p.process(b"\x1b]7501;?\x07\x1b[c");
    assert_eq!(p.callbacks().reply, b"\x1b]7501;?\x1b\\\x1b[?62;22c");
    assert!(p.callbacks().speaks);
}

#[test]
fn a_tab_shows_the_most_pressing_status_its_program_reports() {
    let (input, _sent) = mpsc::channel();
    let mut term = fake_term(input);
    assert_eq!(term.status(), Status::Idle);
    term.feed(b"\x1b]7501;state=working\x07");
    assert_eq!(term.status(), Status::Working);
    term.feed(b"\x1b]7501;state=blocked:kind=permission:msg=UnVuIGxz\x1b\\");
    assert_eq!(term.status(), Status::Blocked, "ended by ST too");
    term.feed(b"\x1b]7501;state=done\x07\x1b]7501;id=sub:state=blocked\x07");
    assert_eq!(
        term.status(),
        Status::Blocked,
        "a subagent waits while the rest is done"
    );
    term.feed(b"\x1b]7501;state=clear:id=sub\x07");
    assert_eq!(term.status(), Status::Done);
    term.feed(b"\x1b]7501;state=bogus\x07\x1b]7501;id=x\x07\x1b]7501;?no\x07");
    assert_eq!(term.status(), Status::Done, "not reports, so ignored");
    term.feed(b"\x1b]7501; id = a/b : state = error \x07");
    assert_eq!(term.status(), Status::Error);
    term.feed(b"\x1b]7501;state=clear:id=a\x07");
    assert_eq!(term.status(), Status::Done, "with the records under it");
    term.feed(b"\x1b]7501;id=c:state=working\x07\x1b]7501;state=clear\x07");
    assert_eq!(term.status(), Status::Idle, "a bare clear clears them all");
    for id in 0..100 {
        term.feed(format!("\x1b]7501;id={id}:state=working\x07").as_bytes());
    }
    assert_eq!(term.parser.callbacks().records.len(), MAX_RECORDS);
}

#[test]
fn typing_in_a_tab_sees_what_its_program_finished() {
    let (input, _sent) = mpsc::channel();
    let mut term = fake_term(input);
    term.feed(b"\x1b]7501;state=done\x07\x1b]7501;id=w:state=working\x07");
    let mut scroll_mode = false;
    term.on_key(
        KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE),
        &mut scroll_mode,
    );
    assert_eq!(term.status(), Status::Working, "only what's done is seen");
    term.feed(b"\x1b]7501;state=clear\x07\x1b]7501;state=error\x07");
    term.paste("x");
    assert_eq!(term.status(), Status::Idle);
}

#[test]
fn an_agent_that_does_not_say_is_guessed_from_its_output() {
    let (input, _sent) = mpsc::channel();
    let mut term = fake_term(input);
    assert!(term.guesses(), "a Claude tab, until it speaks");
    let start = Instant::now();
    let at = |seconds: f64| start + Duration::from_secs_f64(seconds);
    term.output(at(0.1));
    term.output(at(3.0));
    assert!(
        !term.tick(at(9.0)),
        "no task before the user types: a logo shown on start isn't one"
    );
    term.last_key = Some(start);
    term.output(at(0.5));
    term.output(at(0.9));
    assert!(!term.tick(at(5.0)), "a key's echo isn't work");
    term.output(at(10.0));
    term.output(at(11.0));
    assert!(!term.tick(at(11.5)), "nor is a moment's output");
    term.output(at(12.5));
    assert!(term.tick(at(13.0)));
    assert_eq!(term.status(), Status::Working, "output that goes on is");
    assert!(!term.tick(at(15.0)), "still at work");
    assert!(term.tick(at(15.5)));
    assert_eq!(term.status(), Status::Done, "until it stops");
    term.output(at(20.0));
    assert!(!term.tick(at(25.0)));
    assert_eq!(term.status(), Status::Done, "a redraw leaves it done");
    let mut scroll_mode = false;
    term.on_key(
        KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        &mut scroll_mode,
    );
    assert_eq!(term.status(), Status::Idle, "seen");

    term.feed(b"\x1b]7501;?\x07");
    assert!(!term.guesses(), "it speaks for itself");
    term.kind = Kind::Shell;
    term.parser.callbacks_mut().speaks = false;
    assert!(!term.guesses(), "a shell's output is no agent's work");
}

#[test]
fn a_url_is_found_under_the_mouse_even_when_it_wraps() {
    let (input, _sent) = mpsc::channel();
    let mut term = fake_term(input);
    term.origin = (10, 2);
    // An 80-column screen: the long URL fills row 2 and goes on, indented, on row 3.
    let long = format!("  https://claude.ai/oauth?code={}", "x".repeat(49));
    assert_eq!(long.len(), 80);
    term.parser.process(
        format!(
            "PR: https://github.com/o/r/pull/42.\r\n[docs](http://x.io/a)\r\n{long}\r\n  yz&s=1 done\r\n"
        )
        .as_bytes(),
    );
    let at = |column: u16, row: u16| term.url_at(10 + column, 2 + row);
    assert_eq!(at(10, 0).as_deref(), Some("https://github.com/o/r/pull/42"));
    assert_eq!(at(0, 0), None, "not on a URL");
    assert_eq!(at(3, 0), None, "a space");
    assert_eq!(
        at(12, 1).as_deref(),
        Some("http://x.io/a"),
        "a markdown link"
    );
    let wrapped = format!("{}yz&s=1", long.trim_start());
    assert_eq!(at(5, 2), Some(wrapped.clone()));
    assert_eq!(at(3, 3), Some(wrapped), "from the row it goes on in");
    assert_eq!(at(9, 3), None, "the word after it");
    assert_eq!(term.url_at(5, 5), None, "left of the pane");
}

#[test]
fn a_hyperlink_is_found_under_the_mouse_by_the_text_that_stands_for_it() {
    let (input, _sent) = mpsc::channel();
    let mut term = fake_term(input);
    // As Claude Code writes the branch's open pull request in its footer.
    let badge = |number: u16| {
        format!(
            "PR\x1b[39m \x1b]8;id=lh5wy3;https://github.com/o/r/pull/{number}\x07\
             \x1b[38;2;255;193;7m\x1b[4m#{number}\x1b]8;;\x07\x1b[24m\x1b[39m · agents"
        )
    };
    let url = |number: u16| Some(format!("https://github.com/o/r/pull/{number}"));
    term.parser
        .process(format!("#345 is open\r\n{}", badge(345)).as_bytes());
    assert_eq!(term.url_at(3, 1), url(345), "its first character");
    assert_eq!(term.url_at(6, 1), url(345), "its last");
    assert_eq!(term.url_at(2, 1), None, "before it");
    assert_eq!(term.url_at(7, 1), None, "after it");
    assert_eq!(term.url_at(1, 0), None, "the same text, not a link");

    // The footer is written again elsewhere, for another pull request.
    term.parser
        .process(format!("\x1b[H\x1b[2J\r\n\r\n  {}", badge(346)).as_bytes());
    assert_eq!(term.url_at(6, 2), url(346));
    assert_eq!(term.url_at(4, 1), None, "where the first was");

    // Scrolled off the top, and one written while the user looks back at it.
    term.parser.process("\r\n".repeat(24).as_bytes());
    term.parser.screen_mut().set_scrollback(3);
    term.parser
        .process(b"\x1b]8;;http://x.io/a;b?c\x1b\\here\x1b]8;;\x1b\\");
    assert_eq!(term.parser.screen().scrollback(), 3, "the view stays put");
    let rows =
        |term: &Term| -> Vec<u16> { (0..24).filter(|&r| term.url_at(6, r).is_some()).collect() };
    assert_eq!(rows(&term), [2], "{}", term.contents());
    term.parser.screen_mut().set_scrollback(0);
    assert_eq!(term.url_at(0, 23).as_deref(), Some("http://x.io/a;b?c"));

    // Not to a file, or to another app.
    term.parser
        .process(b"\r\n\x1b]8;;file:///etc/passwd\x07passwd\x1b]8;;\x07");
    assert_eq!(term.url_at(0, 23), None);
}

#[test]
fn the_wheel_reaches_programs_that_read_the_mouse() {
    let (input, sent) = mpsc::channel();
    let mut term = fake_term(input);
    term.origin = (10, 2);
    // Claude Code's full-screen mode: SGR reports, 1-based within the pane.
    term.parser.process(b"\x1b[?1049h\x1b[?1002h\x1b[?1006h");
    term.wheel(true, 14, 7);
    assert_eq!(sent.try_recv().unwrap(), b"\x1b[<64;5;6M");
    term.wheel(false, 10, 2);
    assert_eq!(sent.try_recv().unwrap(), b"\x1b[<65;1;1M");

    term.parser.process(b"\x1b[?1006l");
    term.wheel(true, 14, 7);
    assert_eq!(sent.try_recv().unwrap(), b"\x1b[M`%&");

    // Without the mouse, a full-screen program gets arrows instead.
    term.parser.process(b"\x1b[?1002l");
    term.wheel(true, 14, 7);
    assert_eq!(sent.try_recv().unwrap(), b"\x1b[A\x1b[A\x1b[A");
}

#[test]
fn scroll_mode_moves_full_screen_programs() {
    let (input, sent) = mpsc::channel();
    let mut term = fake_term(input);
    term.parser.process(b"\x1b[?1049h\x1b[?1002h\x1b[?1006h");
    let mut scroll_mode = false;
    let mut press = |term: &mut Term, code, modifiers| {
        term.on_key(KeyEvent::new(code, modifiers), &mut scroll_mode)
    };
    press(&mut term, KeyCode::Char('s'), KeyModifiers::ALT);
    press(&mut term, KeyCode::Up, KeyModifiers::NONE);
    assert_eq!(sent.try_recv().unwrap(), b"\x1b[<64;1;1M");
    press(&mut term, KeyCode::PageUp, KeyModifiers::NONE);
    assert_eq!(sent.try_recv().unwrap(), b"\x1b[5~");
    press(&mut term, KeyCode::Home, KeyModifiers::NONE);
    assert_eq!(sent.try_recv().unwrap(), b"\x1b[1;5H");
    press(&mut term, KeyCode::Esc, KeyModifiers::NONE);
    assert!(sent.try_recv().is_err(), "Esc only leaves scroll mode");
    assert!(!scroll_mode);
}

#[test]
fn alt_minus_splits_the_pane_and_a_tab_picked_goes_in_the_focused_half() {
    let (tx, _rx) = mpsc::sync_channel(64);
    let mut terms = Terminals::new(std::env::temp_dir(), tx);
    terms.new_menu();
    terms.new_menu();
    terms.cycle(-1);
    let alt_minus = KeyEvent::new(KeyCode::Char('-'), KeyModifiers::ALT);
    terms.on_key(alt_minus).unwrap();
    assert_eq!(terms.tabs.len(), 3, "a new tab, below");
    let split = |tabs, focus| Some(Split { tabs, focus });
    assert_eq!(terms.split, split([1, 3], 1));
    assert_eq!(terms.half(), Some("below"));

    terms.climb(true);
    assert_eq!((terms.active, terms.half()), (0, Some("above")));
    terms.climb(true);
    assert_eq!(terms.active, 0, "nothing above the half above");
    // Tab 2, in neither half, takes the place of the focused half's.
    terms.cycle(1);
    assert_eq!(terms.split, split([2, 3], 0));
    terms.climb(false);
    assert_eq!(terms.tabs[terms.active].number(), 3);
    terms.new_menu();
    assert_eq!(
        terms.split,
        split([2, 4], 1),
        "a new tab opens in the focused half"
    );

    // Closing a tab the split shows makes the pane whole again, with the other half's tab.
    terms.close_tab();
    assert_eq!((terms.split, terms.half()), (None, None));
    assert_eq!(terms.tabs[terms.active].number(), 2);
    assert_eq!(terms.tabs.len(), 3);

    // Alt+- again puts the split away, and both tabs stay open.
    terms.on_key(alt_minus).unwrap();
    assert!(terms.half().is_some());
    terms.on_key(alt_minus).unwrap();
    assert_eq!((terms.split, terms.tabs.len()), (None, 4));
}

#[test]
fn each_half_draws_its_tab_and_the_mouse_goes_to_the_one_under_it() {
    let (tx, _rx) = mpsc::sync_channel(64);
    let (input, sent) = mpsc::channel();
    let mut terms = Terminals::new(std::env::temp_dir(), tx);
    terms.started = true;
    terms.tabs.push(Tab::Run(Box::new(fake_term(input))));
    terms.next_number = 2;
    terms.tabs[0]
        .term()
        .parser
        .process(b"above https://kalipso.sh");
    terms.toggle_split();

    let mut screen = ratatui::Terminal::new(ratatui::backend::TestBackend::new(40, 12)).unwrap();
    let mut draw = |terms: &mut Terminals| {
        screen
            .draw(|frame| assert!(terms.draw(frame, frame.area(), true).is_none()))
            .unwrap();
        let buffer = screen.backend().buffer().clone();
        move |y: u16| -> String {
            (0..40)
                .map(|x| buffer[(x, y)].symbol().to_owned())
                .collect()
        }
    };
    // The tab row, then 5 rows above, the rule, and 5 rows below.
    let row = draw(&mut terms);
    assert!(row(1).starts_with("above https://kalipso.sh"), "{}", row(1));
    assert_eq!(row(6), "─".repeat(40));
    assert!(row(7).contains("What should this tab run?"), "{}", row(7));
    assert_eq!(terms.tabs[0].term().size, (5, 40), "sized to its half");
    assert_eq!(terms.half_at(3, 2), Some(Rect::new(0, 1, 40, 5)));
    assert_eq!(terms.half_at(3, 6), None, "not on the rule");

    assert_eq!(terms.url_at(10, 1).as_deref(), Some("https://kalipso.sh"));
    let click = |column, row| MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: KeyModifiers::NONE,
    };
    // The wheel scrolls the tab under it, without moving the focus.
    terms.tabs[0]
        .term()
        .parser
        .process(b"\x1b[?1000h\x1b[?1006h");
    let wheel = MouseEvent {
        kind: MouseEventKind::ScrollUp,
        ..click(2, 3)
    };
    terms.on_mouse(wheel).unwrap();
    assert_eq!(sent.try_recv().unwrap(), b"\x1b[<64;3;3M");
    assert_eq!(terms.half(), Some("below"));

    terms.on_mouse(click(3, 2)).unwrap();
    assert_eq!((terms.active, terms.half()), (0, Some("above")));
    let row = draw(&mut terms);
    assert!(row(7).contains("What should this tab run?"), "{}", row(7));
    assert!(row(1).starts_with("above"), "each half keeps its tab");
}

#[test]
fn an_interrupted_agent_is_told_to_continue_once_ready_and_only_if_the_user_says_so() {
    let (tx, _rx) = mpsc::sync_channel(64);
    let (input, sent) = mpsc::channel();
    let mut terms = Terminals::new(std::env::temp_dir(), tx);
    let mut term = fake_term(input);
    term.interrupted = Some(Interrupted::Asking);
    terms.tabs.push(Tab::Run(Box::new(term)));
    assert_eq!(terms.interrupted(), 1);
    assert!(
        terms.saved().0[0].3,
        "saved as working while it waits to hear"
    );

    let start = Instant::now();
    let at = |seconds: f64| start + Duration::from_secs_f64(seconds);
    terms.tick(at(10.0));
    assert!(sent.try_recv().is_err(), "nothing before the user says yes");
    terms.carry_on(true);
    assert_eq!(terms.interrupted(), 0, "answered");
    terms.tick(at(10.0));
    assert!(
        sent.try_recv().is_err(),
        "nothing on screen yet: still starting"
    );

    let term = terms.tabs[0].term();
    term.feed(b"\x1b]7501;state=blocked\x07> ");
    term.last_output = start;
    terms.tick(at(10.0));
    assert!(sent.try_recv().is_err(), "not while it asks something");
    let term = terms.tabs[0].term();
    term.feed(b"\x1b]7501;state=idle\x07");
    term.last_output = start;
    terms.tick(at(1.0));
    assert!(sent.try_recv().is_err(), "not while its output goes on");
    terms.tick(at(10.0));
    assert_eq!(sent.try_recv().unwrap(), CARRY_ON.as_bytes());
    terms.tick(at(10.1));
    assert!(
        sent.try_recv().is_err(),
        "Enter waits, so it isn't taken for a paste"
    );
    assert!(terms.saved().0[0].3);
    terms.tick(at(10.5));
    assert_eq!(sent.try_recv().unwrap(), b"\r");
    assert!(!terms.saved().0[0].3, "told, and it says it's idle");
    terms.tick(at(20.0));
    assert!(sent.try_recv().is_err(), "told once");

    // A no forgets it.
    terms.tabs[0].term().interrupted = Some(Interrupted::Asking);
    terms.carry_on(false);
    terms.tick(at(30.0));
    assert!(sent.try_recv().is_err());
    assert!(!terms.saved().0[0].3);
}

// More coverage: key encoding, scrolling, output, links, tabs and their menu.

use crate::agents::claude::{AGENTS, is_id};
use crate::ui::theme::ACCENTS;
use ratatui::backend::TestBackend;
use ratatui::layout::Position;
use std::fs;

const SHIFT: KeyModifiers = KeyModifiers::SHIFT;
const ALT: KeyModifiers = KeyModifiers::ALT;
const CTRL: KeyModifiers = KeyModifiers::CONTROL;
const PLAIN: KeyModifiers = KeyModifiers::NONE;

/// Every mix of Shift, Alt and Ctrl, with the number xterm sends for it.
const MIXES: [(KeyModifiers, u8); 7] = [
    (SHIFT, 2),
    (ALT, 3),
    (SHIFT.union(ALT), 4),
    (CTRL, 5),
    (SHIFT.union(CTRL), 6),
    (ALT.union(CTRL), 7),
    (SHIFT.union(ALT).union(CTRL), 8),
];

/// A conversation id, as Claude Code makes them.
const ID: &str = "0f8fad5b-d9cb-469f-a165-70867728950e";

/// A tab of `kind` numbered `number` whose program is gone, so nothing it does is real.
fn fake(kind: Kind, number: u64, input: Sender<Vec<u8>>) -> Term {
    let mut term = fake_term(input);
    (term.id, term.kind, term.number) = (1_000_000 + number, kind, number);
    term
}

/// `count` numbered lines of output.
fn lines(count: usize) -> Vec<u8> {
    (0..count)
        .map(|i| format!("line {i}\r\n"))
        .collect::<String>()
        .into_bytes()
}

/// Whether `check` comes true within ten seconds.
fn eventually(check: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if check() {
            return true;
        }
        thread::sleep(Duration::from_millis(20));
    }
    check()
}

/// Presses a key in `term` and returns how far back it is scrolled after.
fn press_in(
    term: &mut Term,
    code: KeyCode,
    modifiers: KeyModifiers,
    scroll_mode: &mut bool,
) -> usize {
    term.on_key(KeyEvent::new(code, modifiers), scroll_mode);
    term.parser.screen().scrollback()
}

/// A pane of tabs whose output nobody reads, in its own folder.
fn terminals(name: &str) -> (Terminals, mpsc::Receiver<Event>) {
    let (tx, rx) = mpsc::sync_channel(256);
    (Terminals::new(crate::test_support::dir(name), tx), rx)
}

/// Draws `terms` in a `width` by `height` screen and returns its rows as text.
fn draw_rows(terms: &mut Terminals, width: u16, height: u16) -> Vec<String> {
    let mut screen = ratatui::Terminal::new(TestBackend::new(width, height)).unwrap();
    screen
        .draw(|frame| assert!(terms.draw(frame, frame.area(), true).is_none()))
        .unwrap();
    let buffer = screen.backend().buffer();
    (0..height)
        .map(|y| (0..width).map(|x| buffer[(x, y)].symbol()).collect())
        .collect()
}

fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
    MouseEvent {
        kind,
        column,
        row,
        modifiers: PLAIN,
    }
}

fn numbers(terms: &Terminals) -> Vec<u64> {
    terms.tabs.iter().map(Tab::number).collect()
}

#[test]
fn the_menu_offers_a_terminal_then_claude_code_then_each_agent_in_order() {
    let kinds: Vec<Kind> = Kind::all().collect();
    assert_eq!(kinds[..2], [Kind::Shell, Kind::Claude]);
    assert_eq!(kinds.len(), 2 + AGENTS.len());
    for (kind, agent) in kinds[2..].iter().zip(&AGENTS) {
        assert_eq!(*kind, Kind::Agent(agent));
        assert_eq!((kind.label(), kind.name()), (agent.label, agent.program));
    }
    assert_eq!(
        (Kind::Shell.label(), Kind::Shell.name()),
        ("Terminal", "terminal")
    );
    assert_eq!(
        (Kind::Claude.label(), Kind::Claude.name()),
        ("Claude Code", "claude")
    );
}

#[test]
fn arrows_home_and_end_carry_the_xterm_modifier_for_every_mix() {
    let keys = [
        (KeyCode::Up, 'A'),
        (KeyCode::Down, 'B'),
        (KeyCode::Right, 'C'),
        (KeyCode::Left, 'D'),
        (KeyCode::Home, 'H'),
        (KeyCode::End, 'F'),
    ];
    for (code, letter) in keys {
        assert_eq!(
            key(code, PLAIN),
            format!("\x1b[{letter}").into_bytes(),
            "{code:?}"
        );
        let application = key_to_bytes(KeyEvent::new(code, PLAIN), true);
        assert_eq!(
            application,
            format!("\x1bO{letter}").into_bytes(),
            "{code:?}"
        );
        for (modifiers, number) in MIXES {
            let expected = format!("\x1b[1;{number}{letter}").into_bytes();
            assert_eq!(key(code, modifiers), expected, "{code:?} {modifiers:?}");
            assert_eq!(
                key_to_bytes(KeyEvent::new(code, modifiers), true),
                expected,
                "a modifier wins over the application cursor mode"
            );
        }
    }
    assert_eq!(
        key(KeyCode::Up, KeyModifiers::SUPER),
        b"\x1b[A",
        "a terminal has no number for Super"
    );
}

#[test]
fn tilde_keys_put_the_modifier_after_their_number() {
    let keys = [
        (KeyCode::Insert, 2),
        (KeyCode::PageUp, 5),
        (KeyCode::PageDown, 6),
        (KeyCode::F(5), 15),
        (KeyCode::F(6), 17),
        (KeyCode::F(7), 18),
        (KeyCode::F(8), 19),
        (KeyCode::F(9), 20),
        (KeyCode::F(10), 21),
        (KeyCode::F(11), 23),
        (KeyCode::F(12), 24),
    ];
    for (code, number) in keys {
        let plain = format!("\x1b[{number}~").into_bytes();
        assert_eq!(key(code, PLAIN), plain, "{code:?}");
        assert_eq!(
            key_to_bytes(KeyEvent::new(code, PLAIN), true),
            plain,
            "the cursor mode doesn't change {code:?}"
        );
        for (modifiers, m) in MIXES {
            let expected = format!("\x1b[{number};{m}~").into_bytes();
            assert_eq!(key(code, modifiers), expected, "{code:?} {modifiers:?}");
        }
    }
}

#[test]
fn f1_to_f4_are_ss3_letters_until_a_modifier_makes_them_csi() {
    for (n, letter) in [(1, 'P'), (2, 'Q'), (3, 'R'), (4, 'S')] {
        assert_eq!(
            key(KeyCode::F(n), PLAIN),
            format!("\x1bO{letter}").into_bytes()
        );
        for (modifiers, m) in MIXES {
            let expected = format!("\x1b[1;{m}{letter}").into_bytes();
            assert_eq!(
                key(KeyCode::F(n), modifiers),
                expected,
                "F{n} {modifiers:?}"
            );
        }
    }
    for n in [0, 13, 24] {
        assert!(key(KeyCode::F(n), PLAIN).is_empty(), "F{n} has no sequence");
    }
}

#[test]
fn ctrl_delete_deletes_a_word_and_other_deletes_carry_their_modifier() {
    assert_eq!(key(KeyCode::Delete, CTRL), b"\x1bd");
    assert_eq!(
        key(KeyCode::Delete, CTRL | ALT),
        b"\x1b\x1bd",
        "Alt adds an escape"
    );
    assert_eq!(
        key(KeyCode::Delete, CTRL | SHIFT),
        b"\x1b[3;6~",
        "with Shift it isn't a word"
    );
    assert_eq!(key(KeyCode::Delete, CTRL | SHIFT | ALT), b"\x1b[3;8~");
    assert_eq!(key(KeyCode::Delete, ALT), b"\x1b[3;3~");
    assert_eq!(key(KeyCode::Delete, SHIFT | ALT), b"\x1b[3;4~");
}

#[test]
fn ctrl_with_a_letter_symbol_or_digit_sends_its_classic_control_byte() {
    let cases = [
        ('a', 1),
        ('z', 26),
        ('Z', 26),
        ('@', 0),
        ('2', 0),
        (' ', 0),
        ('[', 0x1b),
        ('3', 0x1b),
        ('\\', 0x1c),
        ('4', 0x1c),
        (']', 0x1d),
        ('5', 0x1d),
        ('^', 0x1e),
        ('6', 0x1e),
        ('_', 0x1f),
        ('-', 0x1f),
        ('7', 0x1f),
        ('?', 0x7f),
        ('8', 0x7f),
    ];
    for (c, byte) in cases {
        assert_eq!(key(KeyCode::Char(c), CTRL), [byte], "Ctrl+{c}");
    }
    assert_eq!(
        key(KeyCode::Char('c'), CTRL | ALT),
        b"\x1b\x03",
        "Alt adds an escape"
    );
    assert_eq!(
        key(KeyCode::Char('C'), CTRL | SHIFT),
        [3],
        "Shift doesn't change it"
    );
    for c in ['1', '9', '0', 'é', '!'] {
        assert!(
            key(KeyCode::Char(c), CTRL).is_empty(),
            "Ctrl+{c} has no control byte"
        );
    }
}

#[test]
fn alt_puts_an_escape_before_characters_and_the_simple_keys() {
    assert_eq!(key(KeyCode::Char('é'), ALT), "\x1bé".as_bytes());
    assert_eq!(
        key(KeyCode::Char('A'), SHIFT),
        b"A",
        "Shift is in the character"
    );
    assert_eq!(key(KeyCode::Char('A'), SHIFT | ALT), b"\x1bA");
    assert_eq!(key(KeyCode::Enter, ALT), b"\x1b\r");
    assert_eq!(key(KeyCode::Enter, CTRL), b"\r");
    assert_eq!(
        key(KeyCode::Enter, SHIFT | ALT),
        b"\x1b\r",
        "one escape, not two"
    );
    assert_eq!(key(KeyCode::Tab, PLAIN), b"\t");
    assert_eq!(key(KeyCode::Tab, ALT), b"\x1b\t");
    assert_eq!(key(KeyCode::BackTab, PLAIN), b"\x1b[Z");
    assert_eq!(key(KeyCode::BackTab, SHIFT), b"\x1b[Z");
    assert_eq!(key(KeyCode::Esc, ALT), b"\x1b\x1b");
    assert_eq!(key(KeyCode::Backspace, SHIFT), [0x7f]);
    assert_eq!(key(KeyCode::Backspace, CTRL | ALT), b"\x1b\x17");
}

#[test]
fn keys_a_terminal_has_no_bytes_for_send_nothing_and_leave_the_view() {
    let codes = [
        KeyCode::Null,
        KeyCode::CapsLock,
        KeyCode::ScrollLock,
        KeyCode::NumLock,
        KeyCode::PrintScreen,
        KeyCode::Pause,
        KeyCode::Menu,
        KeyCode::KeypadBegin,
    ];
    for code in codes {
        assert!(key(code, PLAIN).is_empty(), "{code:?}");
    }
    let (input, sent) = mpsc::channel();
    let mut term = fake_term(input);
    term.parser.process(&lines(40));
    term.parser.screen_mut().set_scrollback(5);
    let mut scroll_mode = false;
    assert_eq!(
        press_in(&mut term, KeyCode::CapsLock, PLAIN, &mut scroll_mode),
        5
    );
    assert!(sent.try_recv().is_err(), "nothing to send");
    assert_eq!(
        press_in(&mut term, KeyCode::Char('a'), PLAIN, &mut scroll_mode),
        0
    );
    assert_eq!(
        sent.try_recv().unwrap(),
        b"a",
        "a key that types goes back to the bottom"
    );
}

#[test]
fn scroll_mode_moves_through_the_scrollback_of_a_plain_screen() {
    let (input, sent) = mpsc::channel();
    let mut term = fake_term(input);
    // 60 lines on 24 rows leave 37 above the screen.
    term.parser.process(&lines(60));
    let mut on = false;
    assert_eq!(press_in(&mut term, KeyCode::Char('s'), ALT, &mut on), 0);
    assert!(on, "Alt+S turns scroll mode on");
    let mut press = |code| press_in(&mut term, code, PLAIN, &mut on);
    assert_eq!(press(KeyCode::Up), 1);
    assert_eq!(press(KeyCode::Up), 2);
    assert_eq!(press(KeyCode::Down), 1);
    assert_eq!(press(KeyCode::PageUp), 25, "a page is the screen's height");
    assert_eq!(
        press(KeyCode::PageUp),
        37,
        "no further than the oldest line"
    );
    assert_eq!(press(KeyCode::PageDown), 13);
    assert_eq!(press(KeyCode::Home), 37);
    assert_eq!(press(KeyCode::End), 0);
    assert_eq!(press(KeyCode::Down), 0, "nothing below the bottom");
    assert_eq!(press(KeyCode::Home), 37);
    assert!(
        term.contents().starts_with("line 0\nline 1\n"),
        "{}",
        term.contents()
    );
    assert_eq!(press_in(&mut term, KeyCode::Char('x'), PLAIN, &mut on), 37);
    assert!(on, "other keys do nothing");
    assert_eq!(press_in(&mut term, KeyCode::Char('q'), PLAIN, &mut on), 0);
    assert!(!on, "q leaves, at the bottom");
    press_in(&mut term, KeyCode::Char('s'), ALT, &mut on);
    press_in(&mut term, KeyCode::Up, PLAIN, &mut on);
    assert_eq!(press_in(&mut term, KeyCode::Esc, PLAIN, &mut on), 0);
    assert!(!on, "so does Esc");
    assert!(
        sent.try_recv().is_err(),
        "scroll mode sends nothing to a plain screen"
    );

    press_in(&mut term, KeyCode::Char('S'), ALT | SHIFT, &mut on);
    assert!(!on, "Alt+Shift+S isn't scroll mode");
    assert_eq!(sent.try_recv().unwrap(), b"\x1bS", "it types");
}

#[test]
fn scroll_mode_in_a_full_screen_program_sends_the_keys_it_scrolls_by() {
    let (input, sent) = mpsc::channel();
    let mut term = fake_term(input);
    term.parser.process(b"\x1b[?1049h\x1b[?1000h\x1b[?1006h");
    let mut on = true;
    let mut press = |term: &mut Term, code, modifiers| {
        press_in(term, code, modifiers, &mut on);
        sent.try_recv().ok()
    };
    let wheel_down = Some(b"\x1b[<65;1;1M".to_vec());
    assert_eq!(press(&mut term, KeyCode::Down, PLAIN), wheel_down);
    assert_eq!(
        press(&mut term, KeyCode::PageDown, PLAIN),
        Some(b"\x1b[6~".to_vec())
    );
    assert_eq!(
        press(&mut term, KeyCode::End, PLAIN),
        Some(b"\x1b[1;5F".to_vec())
    );
    assert_eq!(
        press(&mut term, KeyCode::PageUp, SHIFT),
        Some(b"\x1b[5~".to_vec()),
        "the user's modifiers are left out"
    );
    assert_eq!(
        press(&mut term, KeyCode::Char('x'), PLAIN),
        None,
        "other keys send nothing"
    );
    // Without the mouse, three arrows, as the program's cursor mode asks.
    term.parser.process(b"\x1b[?1000l\x1b[?1h");
    assert_eq!(
        press(&mut term, KeyCode::Up, PLAIN),
        Some(b"\x1bOA".repeat(3))
    );
    assert_eq!(press(&mut term, KeyCode::Char('q'), PLAIN), None);
    assert!(!on, "q leaves");
}

#[test]
fn paste_without_bracketed_mode_sends_clean_text_with_returns_and_typing_sends_it_raw() {
    let (input, sent) = mpsc::channel();
    let mut term = fake_term(input);
    term.parser.process(&lines(40));
    term.parser.screen_mut().set_scrollback(4);
    term.paste("a\r\nb\nc\td\x07e\x1b[31mé");
    assert_eq!(sent.try_recv().unwrap(), "a\rb\rc\tde[31mé".as_bytes());
    assert_eq!(
        term.parser.screen().scrollback(),
        0,
        "a paste goes back to the bottom"
    );
    term.type_text("ls\x1b\r");
    assert_eq!(
        sent.try_recv().unwrap(),
        b"ls\x1b\r",
        "typed text goes as it is"
    );
}

#[test]
fn the_wheel_scrolls_a_plain_screen_three_rows_at_a_time() {
    let (input, sent) = mpsc::channel();
    let mut term = fake_term(input);
    // 30 lines on 24 rows leave 7 above the screen.
    term.parser.process(&lines(30));
    let mut wheel = |up| {
        term.wheel(up, 0, 0);
        term.parser.screen().scrollback()
    };
    let moves = [true, true, true, false, false, false, false].map(&mut wheel);
    assert_eq!(moves, [3, 6, 7, 4, 1, 0, 0]);
    assert!(sent.try_recv().is_err());
}

#[test]
fn mouse_reports_clamp_or_widen_past_column_223_and_start_at_the_panes_corner() {
    let (input, sent) = mpsc::channel();
    let mut term = fake_term(input);
    term.parser.process(b"\x1b[?1000h");
    term.wheel(false, 300, 0);
    assert_eq!(
        sent.try_recv().unwrap(),
        [0x1b, b'[', b'M', 97, 255, 33],
        "a byte ends at 255"
    );
    term.parser.process(b"\x1b[?1005h");
    term.wheel(true, 300, 0);
    let wide = format!("\x1b[M`{}!", char::from_u32(32 + 301).unwrap());
    assert_eq!(
        sent.try_recv().unwrap(),
        wide.as_bytes(),
        "UTF-8 goes further"
    );
    term.parser.process(b"\x1b[?1006h");
    term.wheel(true, 300, 0);
    assert_eq!(sent.try_recv().unwrap(), b"\x1b[<64;301;1M");
    term.origin = (10, 5);
    term.wheel(true, 2, 1);
    assert_eq!(
        sent.try_recv().unwrap(),
        b"\x1b[<64;1;1M",
        "left of and above the pane"
    );
}

#[test]
fn answers_to_a_programs_questions_go_back_to_it_in_one_write() {
    let (input, sent) = mpsc::channel();
    let mut term = fake_term(input);
    term.feed(b"hello");
    assert!(sent.try_recv().is_err(), "plain output asks nothing");
    term.feed(b"\x1b[6n");
    assert_eq!(
        sent.try_recv().unwrap(),
        b"\x1b[1;6R",
        "the cursor, counted from 1"
    );
    term.feed(b"\x1b[5n\x1b[0c\x1b[>0c");
    assert_eq!(
        sent.try_recv().unwrap(),
        b"\x1b[0n\x1b[?62;22c\x1b[>1;10;0c"
    );
    term.feed(b"\x1b[?6n\x1b[1c\x1b[>1c");
    assert!(
        sent.try_recv().is_err(),
        "questions it doesn't know get no answer"
    );
}

#[test]
fn a_title_keeps_24_characters_without_control_ones_from_osc_0_or_2() {
    let mut p = parser();
    p.process("\x1b]0;a\tb\u{9b}c\x07".as_bytes());
    assert_eq!(p.callbacks().title.as_deref(), Some("abc"));
    p.process(format!("\x1b]2;{}\x07", "é".repeat(30)).as_bytes());
    let long = "é".repeat(24);
    assert_eq!(
        p.callbacks().title,
        Some(long.clone()),
        "characters, not bytes"
    );
    p.process(b"\x1b]1;icon\x07");
    assert_eq!(p.callbacks().title, Some(long), "OSC 1 names only the icon");
    p.process(b"\x1b]2;make; make test\x07");
    assert_eq!(
        p.callbacks().title.as_deref(),
        Some("make; make test"),
        "a title's own ; is part of it"
    );
}

#[test]
fn a_status_report_replaces_its_own_record_and_a_clear_spares_lookalike_ids() {
    let mut p = parser();
    p.process(b"\x1b]7501;\x07\x1b]7501;kind=x\x07");
    let hooks = p.callbacks();
    assert!(
        !hooks.speaks && hooks.records.is_empty(),
        "no state, no report"
    );
    p.process(b"\x1b]7501;state=clear\x07");
    assert!(
        p.callbacks().speaks,
        "clearing nothing still says it speaks"
    );
    for report in [
        "id=a:state=working",
        "id=ab:state=blocked",
        "id=a/b:state=error",
        "id=a:state=done",
    ] {
        p.process(format!("\x1b]7501;{report}\x07").as_bytes());
    }
    let records =
        |p: &vt100::Parser<Hooks>| -> Vec<(String, Status)> { p.callbacks().records.clone() };
    let record = |id: &str, status| (id.to_owned(), status);
    assert_eq!(
        records(&p),
        [
            record("ab", Status::Blocked),
            record("a/b", Status::Error),
            record("a", Status::Done)
        ],
        "the last updated last"
    );
    p.process(b"\x1b]7501;state=clear:id=a\x07");
    assert_eq!(
        records(&p),
        [record("ab", Status::Blocked)],
        "ab isn't under a"
    );
    for id in 0..100 {
        p.process(format!("\x1b]7501;id={id}:state=idle\x07").as_bytes());
    }
    let kept = records(&p);
    assert_eq!(kept.len(), MAX_RECORDS);
    assert_eq!(
        (kept[0].0.as_str(), kept[63].0.as_str()),
        ("36", "99"),
        "the oldest go first"
    );
}

#[test]
fn each_status_has_its_own_mark_and_the_most_pressing_wins() {
    assert_eq!(mark(Status::Idle), Span::raw(""));
    let icons = [
        Status::Working,
        Status::Blocked,
        Status::Done,
        Status::Error,
    ]
    .map(|status| mark(status).content.into_owned());
    assert_eq!(icons, ["●", "?", "✓", "✗"]);
    assert_eq!(
        mark(Status::Blocked).style,
        Style::new()
            .fg(Color::Black)
            .bg(Color::Yellow)
            .add_modifier(Modifier::BOLD),
        "a question stands out on any tab"
    );
    assert_eq!(mark(Status::Done).style.fg, Some(crate::ui::theme::RISE));
    assert_eq!(mark(Status::Error).style.fg, Some(crate::ui::theme::FALL));
    let working = mark(Status::Working).style.fg;
    assert!(
        ACCENTS.iter().any(|(_, color)| working == Some(*color)),
        "in the accent"
    );
    let mut all = [
        Status::Blocked,
        Status::Idle,
        Status::Error,
        Status::Done,
        Status::Working,
    ];
    all.sort();
    assert_eq!(
        all,
        [
            Status::Idle,
            Status::Done,
            Status::Working,
            Status::Error,
            Status::Blocked
        ]
    );
}

#[test]
fn the_guess_has_exact_edges_for_an_echo_work_and_quiet() {
    let (input, _sent) = mpsc::channel();
    let mut term = fake_term(input);
    let start = Instant::now();
    let at = |seconds: f64| start + Duration::from_secs_f64(seconds);
    term.last_key = Some(start);
    term.output(at(1.0));
    assert_eq!(
        term.burst, None,
        "output a second after a key is still its echo"
    );
    term.output(at(1.5));
    assert_eq!(term.burst, Some(at(1.5)));
    term.output(at(3.5));
    assert!(term.tick(at(3.5)), "two seconds of output is work");
    assert_eq!(term.status(), Status::Working);
    assert!(!term.tick(at(6.4)), "under three quiet seconds it still is");
    // Output after a quiet stretch ends the last burst, as done, and starts another.
    term.output(at(7.0));
    assert_eq!((term.status(), term.burst), (Status::Done, Some(at(7.0))));

    let mut terms = Terminals::new(std::env::temp_dir(), mpsc::sync_channel(1).0);
    term.output(at(9.0));
    terms.tabs.push(Tab::Run(Box::new(term)));
    terms.new_menu();
    assert!(terms.tick(at(9.5)), "the pane's tick reaches its tabs");
    assert!(!terms.tick(at(9.6)));
    assert_eq!(terms.statuses(), [0, 1, 0, 0]);

    let term = terms.tabs[0].term();
    term.kind = Kind::Shell;
    term.burst = None;
    term.output(at(20.0));
    assert_eq!(term.burst, None, "a shell's output is never taken for work");
}

#[test]
fn the_window_tab_counts_each_status_and_the_skills_popover_lists_programs() {
    let mut terms = Terminals::new(std::env::temp_dir(), mpsc::sync_channel(1).0);
    let (input, _sent) = mpsc::channel();
    let reports = ["blocked", "working", "working", "done", "error", "idle"];
    for (number, state) in (1..).zip(reports) {
        let mut term = fake(Kind::Claude, number, input.clone());
        term.feed(format!("\x1b]7501;state={state}\x07").as_bytes());
        terms.tabs.push(Tab::Run(Box::new(term)));
    }
    terms.tabs[0].term().session = Some(ID.to_owned());
    terms.next_number = 7;
    terms.new_menu();
    assert_eq!(
        terms.statuses(),
        [1, 2, 1, 1],
        "blocked, working, done and failed; menus not"
    );
    terms.active = 1;
    let programs = terms.programs();
    let listed: Vec<(u64, String, bool)> = (programs.iter())
        .map(|program| (program.number, program.title.clone(), program.active))
        .collect();
    let expected: Vec<(u64, String, bool)> = (1..=6)
        .map(|n| (n, format!("{n} claude"), n == 2))
        .collect();
    assert_eq!(listed, expected, "the menu isn't a program");
    assert_eq!(programs[0].session.as_deref(), Some(ID));
    assert!(programs.iter().all(|program| program.kind == Kind::Claude));
}

#[test]
fn a_tab_is_named_by_its_name_then_its_programs_title_then_what_it_runs() {
    let mut terms = Terminals::new(std::env::temp_dir(), mpsc::sync_channel(1).0);
    let (input, _sent) = mpsc::channel();
    terms
        .tabs
        .push(Tab::Run(Box::new(fake(Kind::Claude, 1, input.clone()))));
    terms
        .tabs
        .push(Tab::Run(Box::new(fake(Kind::Shell, 2, input))));
    terms.next_number = 3;
    terms.new_menu();
    let name = |terms: &Terminals, number| terms.name(number);
    assert_eq!(name(&terms, 1).as_deref(), Some("claude"));
    assert_eq!(name(&terms, 2).as_deref(), Some("terminal"));
    assert_eq!(name(&terms, 3), None, "a menu has no name");
    assert_eq!(name(&terms, 9), None);
    terms.tabs[0].term().feed(b"\x1b]0;Fix the tests\x07");
    assert_eq!(name(&terms, 1).as_deref(), Some("Fix the tests"));
    terms.rename(1, "  review  ");
    assert_eq!(name(&terms, 1).as_deref(), Some("review"), "trimmed");
    terms.tabs[0].term().feed(b"\x1b]0;Other\x07");
    assert_eq!(
        name(&terms, 1).as_deref(),
        Some("review"),
        "a name outlasts titles"
    );
    terms.rename(1, "   ");
    assert_eq!(
        name(&terms, 1).as_deref(),
        Some("Other"),
        "an empty name gives the title back"
    );
    terms.tabs[1].term().feed(b"\x1b]2;\x07");
    assert_eq!(
        name(&terms, 2).as_deref(),
        Some("terminal"),
        "an empty title is none"
    );
    terms.rename(3, "menu");
    let titles: Vec<String> = (terms.tabs.iter().enumerate())
        .map(|(index, tab)| tab.title(index + 1))
        .collect();
    assert_eq!(titles, ["1 Other", "2 terminal", "3 new"]);
}

#[test]
fn the_tab_row_numbers_tabs_by_place_with_their_marks_and_clicks_find_them() {
    let mut terms = Terminals::new(std::env::temp_dir(), mpsc::sync_channel(1).0);
    terms.started = true;
    let (input, _sent) = mpsc::channel();
    let mut claude = fake(Kind::Claude, 1, input.clone());
    claude.feed(b"\x1b]7501;state=working\x07");
    terms.tabs.push(Tab::Run(Box::new(claude)));
    terms.next_number = 2;
    terms.new_menu();
    let mut shell = fake(Kind::Shell, 3, input);
    shell.feed(b"\x1b]2;vim notes.md\x07");
    terms.tabs.push(Tab::Run(Box::new(shell)));
    terms.active = 1;
    let rows = draw_rows(&mut terms, 50, 6);
    assert_eq!(
        rows[0],
        format!("{:<50}", " 1 claude ●  2 new  3 vim notes.md ")
    );
    let hits = [0, 11, 12, 18, 19, 34, 35].map(|column| terms.tab_at(column, 0));
    assert_eq!(
        hits,
        [Some(0), Some(0), Some(1), Some(1), Some(2), Some(2), None]
    );
    assert_eq!(terms.tab_at(5, 1), None, "not on the tab row");
    terms.close_tab();
    assert_eq!(terms.tab_at(20, 0), None, "a tab closed since the draw");
}

#[test]
fn clicking_a_tab_shows_it_a_double_click_renames_it_and_a_drag_moves_it() {
    use MouseButton::Left;
    use MouseEventKind::{Down, Drag, Up};
    let mut terms = Terminals::new(std::env::temp_dir(), mpsc::sync_channel(1).0);
    terms.started = true;
    let (input, _sent) = mpsc::channel();
    terms
        .tabs
        .push(Tab::Run(Box::new(fake(Kind::Claude, 1, input.clone()))));
    terms
        .tabs
        .push(Tab::Run(Box::new(fake(Kind::Shell, 2, input))));
    terms.next_number = 3;
    terms.new_menu();
    terms.active = 0;
    // " 1 claude " is columns 0 to 9, " 2 terminal " 10 to 21 and " 3 new " 22 to 28.
    draw_rows(&mut terms, 40, 6);
    terms.scroll_mode = true;
    assert_eq!(terms.on_mouse(mouse(Down(Left), 12, 0)), Ok(None));
    assert_eq!(
        (terms.active, terms.dragging, terms.scroll_mode),
        (1, Some(1), false)
    );
    assert_eq!(
        terms.on_mouse(mouse(Up(Left), 12, 0)),
        Ok(None),
        "let go where it went down"
    );
    assert_eq!(numbers(&terms), [1, 2, 3]);
    assert_eq!(
        terms.on_mouse(mouse(Down(Left), 12, 0)),
        Ok(Some(2)),
        "rename tab 2"
    );
    terms.on_mouse(mouse(Up(Left), 12, 0)).unwrap();

    terms.on_mouse(mouse(Down(Left), 3, 0)).unwrap();
    assert_eq!(terms.on_mouse(mouse(Drag(Left), 15, 0)), Ok(None));
    assert_eq!(
        numbers(&terms),
        [1, 2, 3],
        "a drag moves nothing until it ends"
    );
    assert_eq!(terms.on_mouse(mouse(Up(Left), 25, 0)), Ok(None));
    assert_eq!(numbers(&terms), [2, 3, 1], "dropped on the last tab");
    assert_eq!((terms.active, terms.dragging), (2, None));

    let rows = draw_rows(&mut terms, 40, 6);
    assert!(
        rows[0].starts_with(" 1 terminal  2 new  3 claude "),
        "{}",
        rows[0]
    );
    terms.on_mouse(mouse(Down(Left), 15, 0)).unwrap();
    terms.on_mouse(mouse(Up(Left), 15, 0)).unwrap();
    assert_eq!(
        terms.on_mouse(mouse(Down(Left), 15, 0)),
        Ok(None),
        "a menu has no name to change"
    );
}

#[test]
fn the_menu_moves_with_arrows_and_vim_keys_and_esc_closes_it() {
    let mut terms = Terminals::new(std::env::temp_dir(), mpsc::sync_channel(1).0);
    terms.new_menu();
    let press = |terms: &mut Terminals, code| {
        terms.on_key(KeyEvent::new(code, PLAIN)).unwrap();
        match terms.tabs.get(terms.active) {
            Some(Tab::Menu { selected, .. }) => Some(*selected),
            _ => None,
        }
    };
    assert_eq!(
        press(&mut terms, KeyCode::Up),
        Some(0),
        "nothing above the first"
    );
    press(&mut terms, KeyCode::Down);
    assert_eq!(press(&mut terms, KeyCode::Char('j')), Some(2));
    assert_eq!(press(&mut terms, KeyCode::Char('k')), Some(1));
    for _ in 0..20 {
        press(&mut terms, KeyCode::Down);
    }
    let last = Kind::all().count() - 1;
    assert_eq!(
        press(&mut terms, KeyCode::Down),
        Some(last),
        "nothing below the last"
    );
    assert_eq!(
        press(&mut terms, KeyCode::Char('z')),
        Some(last),
        "not a choice's key"
    );
    assert_eq!(terms.hints(), Some(MENU_HINTS));
    assert_eq!(press(&mut terms, KeyCode::Esc), None);
    assert!(terms.tabs.is_empty(), "Esc closes it");
    assert_eq!(terms.reopen(), Ok(false), "a menu isn't kept to reopen");
    assert_eq!(terms.hints(), None);
}

#[test]
fn a_key_or_enter_in_the_menu_starts_that_program_in_the_tab() {
    let (mut terms, _rx) = terminals("term-menu-pick");
    terms.new_menu();
    terms.new_menu();
    let press = |terms: &mut Terminals, code| terms.on_key(KeyEvent::new(code, PLAIN)).unwrap();
    press(&mut terms, KeyCode::Char('1'));
    assert_eq!(terms.active_kind(), Some(Kind::Shell));
    assert_eq!(
        (numbers(&terms), terms.active),
        (vec![1, 2], 1),
        "in place, by its number"
    );
    terms.cycle(-1);
    press(&mut terms, KeyCode::Down);
    press(&mut terms, KeyCode::Down);
    press(&mut terms, KeyCode::Enter);
    assert_eq!(terms.active_kind(), Some(Kind::Agent(&AGENTS[0])));
    terms.new_menu();
    press(&mut terms, KeyCode::Char('d'));
    assert_eq!(
        terms.active_kind(),
        Some(Kind::Agent(&AGENTS[10])),
        "the last key"
    );
    assert_eq!((numbers(&terms), terms.hints()), (vec![1, 2, 3], None));
}

#[test]
fn the_menu_lists_every_choice_with_its_key_and_a_click_on_one_starts_it() {
    let (mut terms, _rx) = terminals("term-menu-click");
    terms.started = true;
    terms.new_menu();
    terms.on_key(KeyEvent::new(KeyCode::Down, PLAIN)).unwrap();
    let mut screen = ratatui::Terminal::new(TestBackend::new(60, 20)).unwrap();
    screen
        .draw(|frame| assert!(terms.draw(frame, frame.area(), true).is_none()))
        .unwrap();
    let buffer = screen.backend().buffer().clone();
    let row = |y: u16| -> String { (0..60).map(|x| buffer[(x, y)].symbol()).collect() };
    let choices = terms.choices.0.clone();
    assert_eq!(choices.len(), Kind::all().count());
    let first = choices[0].1;
    assert!(
        row(first.y - 2).contains("What should this tab run?"),
        "{}",
        row(first.y - 2)
    );
    for ((index, rect), (key, kind)) in choices.iter().zip(MENU_KEYS.chars().zip(Kind::all())) {
        assert_eq!(
            *rect,
            Rect {
                y: first.y + *index as u16,
                ..first
            },
            "one under another"
        );
        let text = format!("  {key} {}  ", kind.label());
        assert!(row(rect.y).contains(&text), "{}", row(rect.y));
    }
    let chosen = buffer[(first.x, first.y + 1)].style();
    assert_eq!(chosen.fg, Some(Color::Black), "the chosen one is a button");
    assert!(chosen.add_modifier.contains(Modifier::BOLD));
    assert!(ACCENTS.iter().any(|(_, color)| chosen.bg == Some(*color)));
    assert_eq!(buffer[(first.x, first.y)].fg, Color::White);
    let style = button_style();
    assert_eq!(
        (style.fg, style.add_modifier),
        (Some(Color::Black), Modifier::BOLD)
    );

    let click = mouse(
        MouseEventKind::Down(MouseButton::Left),
        first.x + 1,
        first.y,
    );
    assert_eq!(terms.on_mouse(click), Ok(None));
    assert_eq!(terms.active_kind(), Some(Kind::Shell), "the first choice");
}

#[test]
fn the_first_draw_opens_claude_code_and_an_empty_pane_says_how_to_open_a_tab() {
    let (mut terms, _rx) = terminals("term-first-draw");
    draw_rows(&mut terms, 90, 1);
    assert!(
        terms.tabs.is_empty() && !terms.started,
        "too short to draw, so nothing starts"
    );
    let rows = draw_rows(&mut terms, 90, 6);
    assert_eq!(terms.active_kind(), Some(Kind::Claude));
    assert!(
        terms.tabs[0].term().session.as_deref().is_some_and(is_id),
        "its own conversation"
    );
    assert!(rows[0].starts_with(" 1 claude "), "{}", rows[0]);
    draw_rows(&mut terms, 90, 6);
    assert_eq!(terms.tabs.len(), 1, "only the first draw opens one");
    terms.close_tab();
    let rows = draw_rows(&mut terms, 90, 6);
    let hint = "No tab open. Alt+T opens a terminal, Claude Code, Codex or another coding agent.";
    assert_eq!(rows[0], format!("{hint:<90}"));
}

#[test]
fn the_install_button_sits_under_the_answer_and_hides_while_scrolled_back() {
    let (input, sent) = mpsc::channel();
    let mut term = fake_term(input);
    term.feed(b"Install Claude Code? [y/N] \x1b]kalipso-install;on\x07");
    let mut screen = ratatui::Terminal::new(TestBackend::new(40, 6)).unwrap();
    let mut draw = |term: &mut Term| {
        screen
            .draw(|frame| term.draw(frame, frame.area(), true, false))
            .unwrap();
        let buffer = screen.backend().buffer();
        let row = |y| (0..40).map(|x| buffer[(x, y)].symbol()).collect::<String>();
        term.install.map(|button| (button, row(button.y)))
    };
    let (button, row) = draw(&mut term).unwrap();
    assert_eq!(button, Rect::new(4, 1, 21, 1), "under the line it asks on");
    assert!(row.starts_with("     Install Claude Code "), "{row}");
    term.feed(b"\r\n\r\n\r\n\r\n\r\n");
    assert_eq!(
        draw(&mut term).unwrap().0.y,
        5,
        "on the bottom row it stays on screen"
    );
    term.feed(&lines(10));
    term.parser.screen_mut().set_scrollback(1);
    assert_eq!(draw(&mut term), None, "not while scrolled back");
    term.parser.screen_mut().set_scrollback(0);
    let (button, _) = draw(&mut term).unwrap();
    assert!(!term.click_install(button.x - 1, button.y), "left of it");
    assert!(sent.try_recv().is_err());
    assert!(
        term.click_install(button.right() - 1, button.y),
        "its last column"
    );
    assert_eq!(sent.try_recv().unwrap(), b"y\r");
    assert!(!term.click_install(button.x, button.y), "answered once");
}

#[test]
fn the_cursor_shows_only_in_a_focused_tab_at_the_bottom_of_its_output() {
    let (input, _sent) = mpsc::channel();
    let mut term = fake_term(input);
    term.parser.process(b"ab");
    let mut screen = ratatui::Terminal::new(TestBackend::new(30, 10)).unwrap();
    let area = Rect::new(3, 2, 20, 5);
    let mut cursor = |term: &mut Term, focused, scroll_mode| {
        screen
            .draw(|frame| term.draw(frame, area, focused, scroll_mode))
            .unwrap();
        let backend = screen.backend();
        backend.cursor_visible().then(|| backend.cursor_position())
    };
    assert_eq!(cursor(&mut term, true, false), Some(Position::new(5, 2)));
    assert_eq!(
        (term.size, term.origin),
        ((5, 20), (3, 2)),
        "sized and placed to its area"
    );
    assert_eq!(term.parser.screen().size(), (5, 20));
    assert_eq!(
        cursor(&mut term, false, false),
        None,
        "not without the focus"
    );
    assert_eq!(cursor(&mut term, true, true), None, "nor in scroll mode");
    term.parser.process(b"\x1b[?25l");
    assert_eq!(
        cursor(&mut term, true, false),
        None,
        "nor when the program hides it"
    );
    term.parser.process(b"\x1b[?25h");
    term.parser.process(&lines(10));
    term.parser.screen_mut().set_scrollback(2);
    assert_eq!(
        cursor(&mut term, true, false),
        None,
        "nor while scrolled back"
    );
    term.parser.screen_mut().set_scrollback(0);
    assert_eq!(
        cursor(&mut term, true, false),
        Some(Position::new(3, 6)),
        "the bottom row"
    );
}

#[test]
fn a_written_url_ends_before_quotes_brackets_and_closing_punctuation() {
    let (input, _sent) = mpsc::channel();
    let mut term = fake_term(input);
    let rows = [
        "(see https://a.io/x). \"https://b.io\" <https://c.io/p?q=1>",
        "`http://d.io`, url=https://e.io! [https://f.io] https:// x",
    ];
    term.parser.process(rows.join("\r\n").as_bytes());
    let at = |row: u16, text: &str, offset: usize| {
        let column = rows[row as usize].find(text).unwrap() + offset;
        term.url_at(column as u16, row)
    };
    assert_eq!(at(0, "https://a.io", 0).as_deref(), Some("https://a.io/x"));
    assert_eq!(
        at(0, "x).", 2),
        Some("https://a.io/x".into()),
        "on the dot after it"
    );
    assert_eq!(at(0, "https://b.io", 3).as_deref(), Some("https://b.io"));
    assert_eq!(at(0, "\"https://b.io", 0), None, "on its quote");
    assert_eq!(
        at(0, "https://c.io", 0).as_deref(),
        Some("https://c.io/p?q=1")
    );
    assert_eq!(at(1, "http://d.io", 0).as_deref(), Some("http://d.io"));
    assert_eq!(
        at(1, "url=", 0).as_deref(),
        Some("https://e.io"),
        "glued to a word"
    );
    assert_eq!(at(1, "https://f.io", 0).as_deref(), Some("https://f.io"));
    assert_eq!(at(1, "https:// x", 0), None, "a scheme alone isn't a URL");
    assert_eq!(term.url_at(0, 24), None, "below the screen");
    assert_eq!(term.url_at(80, 0), None, "right of it");
}

#[test]
fn wide_characters_before_a_url_keep_its_columns() {
    let (input, _sent) = mpsc::channel();
    let mut term = fake_term(input);
    // 日 and 本 take two columns each, so the URL starts at column 5.
    term.parser.process("日本 https://a.io/x 終".as_bytes());
    assert_eq!(term.url_at(5, 0).as_deref(), Some("https://a.io/x"));
    assert_eq!(
        term.url_at(18, 0).as_deref(),
        Some("https://a.io/x"),
        "its last character"
    );
    assert_eq!(term.url_at(19, 0), None, "the space after it");
    assert_eq!(term.url_at(1, 0), None, "the second half of 日");
    assert_eq!(term.url_at(20, 0), None);
}

#[test]
fn hyperlinks_are_kept_by_their_text_the_latest_winning_and_only_on_one_row() {
    let (input, _sent) = mpsc::channel();
    let mut term = fake_term(input);
    let links = |term: &Term| -> Vec<String> {
        (term.parser.callbacks().links.iter())
            .map(|(_, url)| url.clone())
            .collect()
    };
    // The same text and style twice: the link written last opens from both.
    term.parser.process(
        b"\x1b]8;;https://a.io\x07#1\x1b]8;;\x07\r\n\x1b]8;;https://b.io\x07#1\x1b]8;;\x07\r\n",
    );
    assert_eq!(term.url_at(0, 0).as_deref(), Some("https://b.io"));
    assert_eq!(term.url_at(1, 1).as_deref(), Some("https://b.io"));
    assert_eq!(
        links(&term),
        ["https://b.io"],
        "one record for the same text"
    );
    // A link that starts before the last one ends ends it.
    term.parser
        .process(b"\x1b]8;;https://c.io\x07C\x1b]8;;https://d.io\x07D\x1b]8;;\x07\r\n");
    assert_eq!(term.url_at(0, 2).as_deref(), Some("https://c.io"));
    assert_eq!(term.url_at(1, 2).as_deref(), Some("https://d.io"));
    // One whose text goes on to the next row, one with no text and a mail link aren't kept.
    term.parser.process(
        b"\x1b]8;;https://e.io\x07one\r\ntwo\x1b]8;;\x07\x1b]8;;https://f.io\x07\x1b]8;;\x07\
          \x1b]8;;mailto:a@b.io\x07mail\x1b]8;;\x07\r\n",
    );
    assert_eq!(
        (term.url_at(0, 3), term.url_at(0, 4), term.url_at(4, 4)),
        (None, None, None)
    );
    assert_eq!(
        links(&term),
        ["https://b.io", "https://c.io", "https://d.io"]
    );
    for i in 0..300 {
        term.parser
            .process(format!("\x1b]8;;https://x.io/{i}\x07{i:03}\x1b]8;;\x07\r\n").as_bytes());
    }
    let kept = links(&term);
    assert_eq!(kept.len(), MAX_LINKS);
    assert_eq!(
        (kept[0].as_str(), kept[255].as_str()),
        ("https://x.io/44", "https://x.io/299")
    );
}

#[test]
fn shift_arrows_switch_tabs_and_other_keys_go_to_the_active_program() {
    let mut terms = Terminals::new(std::env::temp_dir(), mpsc::sync_channel(1).0);
    let (first, to_first) = mpsc::channel();
    let (second, to_second) = mpsc::channel();
    terms
        .tabs
        .push(Tab::Run(Box::new(fake(Kind::Claude, 1, first))));
    terms
        .tabs
        .push(Tab::Run(Box::new(fake(Kind::Shell, 2, second))));
    let press = |terms: &mut Terminals, code, modifiers| {
        terms.on_key(KeyEvent::new(code, modifiers)).unwrap();
        terms.active
    };
    press(&mut terms, KeyCode::Char('x'), PLAIN);
    assert_eq!(to_first.try_recv().unwrap(), b"x");
    assert_eq!(press(&mut terms, KeyCode::Right, SHIFT), 1);
    assert!(
        to_first.try_recv().is_err() && to_second.try_recv().is_err(),
        "switching sends nothing"
    );
    press(&mut terms, KeyCode::Char('y'), PLAIN);
    assert_eq!(to_second.try_recv().unwrap(), b"y");
    assert_eq!(
        press(&mut terms, KeyCode::Right, SHIFT),
        0,
        "round to the first"
    );
    assert_eq!(
        press(&mut terms, KeyCode::Left, SHIFT),
        1,
        "and back to the last"
    );
    press(&mut terms, KeyCode::Char('s'), ALT);
    assert_eq!(
        (terms.scroll_mode, terms.hints()),
        (true, Some(SCROLL_HINTS))
    );
    terms.cycle(1);
    assert!(!terms.scroll_mode, "another tab isn't in scroll mode");
    terms.show(2);
    assert_eq!(terms.active, 1);
    terms.show(9);
    assert_eq!(terms.active, 1, "no tab 9");

    let mut empty = Terminals::new(std::env::temp_dir(), mpsc::sync_channel(1).0);
    empty.cycle(1);
    assert_eq!(
        empty.on_key(KeyEvent::new(KeyCode::Char('a'), PLAIN)),
        Ok(())
    );
    assert_eq!(
        (empty.active, empty.active_kind(), empty.active_cwd()),
        (0, None, None)
    );
}

#[test]
fn typing_and_pasting_reach_the_active_program_but_not_a_menu() {
    let mut terms = Terminals::new(std::env::temp_dir(), mpsc::sync_channel(1).0);
    let (input, sent) = mpsc::channel();
    terms
        .tabs
        .push(Tab::Run(Box::new(fake(Kind::Shell, 1, input))));
    terms.next_number = 2;
    terms.type_text("ls\r");
    assert_eq!(sent.try_recv().unwrap(), b"ls\r");
    terms.paste("a\nb");
    assert_eq!(sent.try_recv().unwrap(), b"a\rb");
    terms.tabs[0].term().parser.process(b"https://kalipso.sh");
    terms.new_menu();
    terms.type_text("ls\r");
    terms.paste("x");
    assert!(sent.try_recv().is_err(), "a menu takes neither");
    assert_eq!(terms.url_at(3, 0), None, "nor shows a URL");
    assert_eq!((terms.active_kind(), terms.active_cwd()), (None, None));
    terms.cycle(1);
    assert_eq!(terms.url_at(3, 0).as_deref(), Some("https://kalipso.sh"));
}

#[test]
fn output_and_exits_reach_only_the_tab_they_belong_to() {
    let mut terms = Terminals::new(std::env::temp_dir(), mpsc::sync_channel(1).0);
    let (input, _sent) = mpsc::channel();
    for number in 1..=3 {
        terms.tabs.push(Tab::Run(Box::new(fake(
            Kind::Claude,
            number,
            input.clone(),
        ))));
    }
    terms.active = 2;
    terms.on_output(1_000_002, b"hello");
    terms.on_output(9, b"stray");
    let screens: Vec<bool> = (terms.tabs.iter_mut())
        .map(|tab| tab.term().contents().contains("hello"))
        .collect();
    assert_eq!(screens, [false, true, false]);
    terms.on_exit(9);
    assert_eq!(terms.tabs.len(), 3, "no tab has that id");
    terms.rename(3, "db");
    terms.scroll_mode = true;
    terms.on_exit(1_000_003);
    assert_eq!(
        (numbers(&terms), terms.active, terms.scroll_mode),
        (vec![1, 2], 1, false)
    );
    let last = terms.closed.last().cloned();
    assert_eq!(
        last,
        Some(((Kind::Claude, None, Some("db".to_owned()), false), None)),
        "kept to reopen"
    );
    terms.on_exit(1_000_001);
    assert_eq!((numbers(&terms), terms.active), (vec![2], 0));
}

#[test]
fn a_split_needs_a_tab_to_split_and_without_one_the_mouse_goes_to_the_active_tab() {
    let mut terms = Terminals::new(std::env::temp_dir(), mpsc::sync_channel(1).0);
    terms.toggle_split();
    assert_eq!(
        (terms.tabs.len(), terms.split, terms.half()),
        (1, None, None),
        "just a menu"
    );
    terms.new_menu();
    terms.climb(true);
    assert_eq!(terms.active, 1, "no half to climb to");
    assert_eq!((terms.half_at(0, 1), terms.under(0, 1)), (None, 1));
    terms.activate_at(0, 1);
    assert_eq!(terms.active, 1);
}

#[test]
fn the_next_claude_tab_continues_the_conversation_it_is_given_unless_it_has_a_prompt() {
    let (mut terms, _rx) = terminals("term-resume");
    terms.resume = Some(ID.to_owned());
    terms.new_tab(Kind::Claude, Some("fix the tests")).unwrap();
    let first = terms.tabs[0].term().session.clone().unwrap();
    assert!(is_id(&first) && first != ID, "a prompt starts a new one");
    assert_eq!(terms.resume.as_deref(), Some(ID), "kept for the next");
    terms.new_tab(Kind::Shell, None).unwrap();
    assert_eq!(
        terms.tabs[1].term().session,
        None,
        "a terminal has no conversation"
    );
    assert_eq!(terms.resume.as_deref(), Some(ID), "nor takes one");
    terms.new_tab(Kind::Claude, None).unwrap();
    assert_eq!(terms.tabs[2].term().session.as_deref(), Some(ID));
    assert_eq!(terms.resume, None, "taken");
    terms.resume = Some("not an id; rm -rf ~".to_owned());
    terms.new_tab(Kind::Claude, None).unwrap();
    let last = terms.tabs[3].term().session.clone().unwrap();
    assert!(is_id(&last), "an id that isn't one is replaced: {last}");
    assert_eq!(numbers(&terms), [1, 2, 3, 4]);
}

#[test]
fn restoring_reopens_each_saved_tab_with_its_name_and_conversation() {
    let (mut terms, _rx) = terminals("term-restore");
    let codex = Kind::Agent(&AGENTS[0]);
    let saved = vec![
        (Kind::Shell, None, Some("server".to_owned()), false),
        (Kind::Claude, Some(ID.to_owned()), None, false),
        (codex, None, None, false),
        (
            Kind::Claude,
            Some("../../etc".to_owned()),
            Some("review".to_owned()),
            false,
        ),
    ];
    assert_eq!(terms.restore(saved, 7), None, "every tab starts");
    assert_eq!(terms.active, 3, "the active one, as far as there are tabs");
    assert!(
        terms.started,
        "so the first draw opens no Claude tab of its own"
    );
    assert!(terms.resume_last.is_empty());
    let (tabs, active) = terms.saved();
    assert_eq!(active, 3);
    assert_eq!(
        tabs[..3],
        [
            (Kind::Shell, None, Some("server".to_owned()), false),
            (Kind::Claude, Some(ID.to_owned()), None, false),
            (codex, None, None, false),
        ]
    );
    let (kind, session, name, _) = &tabs[3];
    assert_eq!((*kind, name.as_deref()), (Kind::Claude, Some("review")));
    assert!(
        session
            .as_deref()
            .is_some_and(|id| is_id(id) && id != "../../etc"),
        "{session:?}"
    );
    let titles: Vec<String> = terms.programs().into_iter().map(|p| p.title).collect();
    assert_eq!(titles, ["1 server", "2 claude", "3 codex", "4 review"]);
    assert_eq!(terms.next_number, 5);

    let (mut empty, _rx) = terminals("term-restore-empty");
    assert_eq!(empty.restore(Vec::new(), 2), None);
    assert!(
        empty.tabs.is_empty() && !empty.started,
        "the first draw still opens Claude"
    );
}

#[test]
fn saved_tabs_leave_menus_out_and_count_the_active_one_among_programs() {
    let mut terms = Terminals::new(std::env::temp_dir(), mpsc::sync_channel(1).0);
    let (input, _sent) = mpsc::channel();
    terms.new_menu();
    terms
        .tabs
        .push(Tab::Run(Box::new(fake(Kind::Shell, 2, input.clone()))));
    terms
        .tabs
        .push(Tab::Run(Box::new(fake(Kind::Claude, 3, input))));
    terms.tabs[2].term().session = Some(ID.to_owned());
    terms.rename(2, "logs");
    terms.active = 2;
    let tabs = vec![
        (Kind::Shell, None, Some("logs".to_owned()), false),
        (Kind::Claude, Some(ID.to_owned()), None, false),
    ];
    assert_eq!(terms.saved(), (tabs, 1));
    terms.active = 0;
    assert_eq!(terms.saved().1, 0, "with a menu active, the first");
}

#[test]
fn a_shell_of_its_own_starts_in_its_folder() {
    let dir = crate::test_support::dir("term-shell-in");
    let (tx, _rx) = mpsc::sync_channel(64);
    let term = shell_in(&dir, tx).unwrap();
    assert_eq!(
        (term.kind, term.number, term.size),
        (Kind::Shell, 1, (24, 80))
    );
    assert!(
        eventually(|| term.cwd().as_deref() == Some(dir.as_path())),
        "{:?}",
        term.cwd()
    );
}

#[test]
fn a_closed_terminal_reopens_in_its_folder_with_its_name_or_else_in_the_project() {
    let (mut terms, _rx) = terminals("term-reopen-root");
    let root = terms.root.clone();
    let dir = crate::test_support::dir("term-reopen-dir");
    terms.new_shell_in(&dir).unwrap();
    assert!(eventually(
        || terms.active_cwd().as_deref() == Some(dir.as_path())
    ));
    terms.rename(1, "logs");
    terms.close_tab();
    assert!(terms.tabs.is_empty());
    assert_eq!(terms.reopen(), Ok(true));
    assert!(
        eventually(|| terms.active_cwd().as_deref() == Some(dir.as_path())),
        "its folder"
    );
    assert_eq!(terms.name(2).as_deref(), Some("logs"), "with its name");
    terms.close_tab();
    fs::remove_dir(&dir).unwrap();
    assert_eq!(terms.reopen(), Ok(true));
    assert!(
        eventually(|| terms.active_cwd().as_deref() == Some(root.as_path())),
        "the folder is gone"
    );
    assert_eq!(terms.active_kind(), Some(Kind::Shell));
    assert_eq!(terms.reopen(), Ok(false), "nothing else closed");
}

#[test]
fn duplicating_a_tab_runs_the_same_program_in_the_same_place() {
    let (mut terms, _rx) = terminals("term-duplicate");
    assert_eq!(terms.duplicate(), Ok(()));
    assert!(terms.tabs.is_empty(), "nothing to duplicate");
    terms.new_menu();
    terms.duplicate().unwrap();
    assert_eq!(
        (terms.tabs.len(), terms.active, terms.active_kind()),
        (2, 1, None),
        "another menu"
    );

    let sub = terms.root.join("sub folder");
    fs::create_dir(&sub).unwrap();
    terms.new_shell_in(&sub).unwrap();
    assert!(eventually(
        || terms.active_cwd().as_deref() == Some(sub.as_path())
    ));
    terms.duplicate().unwrap();
    assert_eq!(
        (terms.tabs.len(), terms.active, terms.active_kind()),
        (4, 3, Some(Kind::Shell))
    );
    assert!(
        eventually(|| terms.active_cwd().as_deref() == Some(sub.as_path())),
        "where the first is"
    );

    let (input, _sent) = mpsc::channel();
    let mut claude = fake(Kind::Claude, 9, input);
    claude.session = Some(ID.to_owned());
    terms.tabs.push(Tab::Run(Box::new(claude)));
    terms.active = 4;
    terms.duplicate().unwrap();
    let copy = terms.tabs[5].term();
    assert_eq!(copy.kind, Kind::Claude);
    let session = copy.session.clone();
    assert!(
        session.as_deref().is_some_and(|id| is_id(id) && id != ID),
        "a new conversation"
    );
}
