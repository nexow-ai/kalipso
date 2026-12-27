//! Unit tests for `src/panes/browser.rs`. Compiled as its `tests` module through the `#[path]`
//! there, so they reach private items.

use super::*;

use std::sync::mpsc::{Receiver, sync_channel};
use std::time::Instant;

use crossterm::event::KeyEventKind;
use ratatui::Terminal;
use ratatui::backend::TestBackend;

#[test]
fn an_address_is_typed_as_a_port_a_file_or_a_site() {
    let dir = crate::test_support::dir("browser-address");
    std::fs::write(dir.join("page one.html"), "<p>hi</p>").unwrap();
    let file = format!("file://{}/page%20one.html", dir.display());
    for (typed, wanted) in [
        ("5173", "http://localhost:5173"),
        (":8080", "http://localhost:8080"),
        ("localhost:3000/a", "http://localhost:3000/a"),
        ("127.0.0.1:4000", "http://127.0.0.1:4000"),
        ("example.com", "https://example.com"),
        ("https://kalipso.sh/docs", "https://kalipso.sh/docs"),
        ("about:blank", "about:blank"),
        ("page one.html", file.as_str()),
    ] {
        assert_eq!(address(typed, &dir), wanted, "{typed}");
    }
}

#[test]
fn a_page_gets_the_room_or_its_device_fitted_to_it() {
    // The pane's size, in pixels of a screen whose cells are 20 tall, and 40 on a dense one.
    let fit = given(0, false, (1000, 600), 20);
    assert_eq!(
        (fit.width, fit.height, fit.scale, fit.touch),
        (1000, 600, 1.0, false)
    );
    let dense = given(0, false, (2000, 1200), 40);
    assert_eq!((dense.width, dense.height, dense.scale), (1000, 600, 2.0));
    // A phone is 390 × 844, made as big as fits.
    let phone = given(1, false, (1000, 422), 20);
    assert_eq!(
        (phone.width, phone.height, phone.scale, phone.touch),
        (390, 844, 0.5, true)
    );
    let turned = given(1, true, (1000, 422), 20);
    assert_eq!((turned.width, turned.height), (844, 390));
}

#[test]
fn a_point_on_the_picture_is_a_share_of_it_however_it_was_fitted() {
    let cell = (10, 20);
    // 400 × 200 pixels drawn in 40 × 10 cells from cell (5, 2): as big as it is.
    let drawn = Rect::new(5, 2, 40, 10);
    let at = |x, y| on_picture((x, y), drawn, (400, 200), cell).unwrap();
    assert_eq!(at(50.0, 40.0), (0.0, 0.0));
    assert_eq!(at(250.0, 140.0), (0.5, 0.5));
    // Made half as big to fit 20 × 5 cells.
    let small = Rect::new(5, 2, 20, 5);
    let at = on_picture((150.0, 90.0), small, (400, 200), cell).unwrap();
    assert_eq!(at, (0.5, 0.5));
    assert_eq!(on_picture((0.0, 0.0), drawn, (0, 0), cell), None);
}

#[test]
fn keys_are_pressed_and_released_typing_what_they_type() {
    let press = |code, modifiers| key_messages(KeyEvent::new(code, modifiers)).unwrap();
    let [down, up] = press(KeyCode::Char('a'), KeyModifiers::NONE);
    assert_eq!(
        (&down["type"], &down["text"], &down["code"]),
        (&json!("keyDown"), &json!("a"), &json!("KeyA"))
    );
    assert_eq!((&up["type"], up.get("text")), (&json!("keyUp"), None));
    let [down, _] = press(KeyCode::Char('a'), KeyModifiers::CONTROL);
    assert_eq!(
        (&down["type"], &down["modifiers"], &down["commands"]),
        (&json!("rawKeyDown"), &json!(2), &json!(["selectAll"]))
    );
    let [down, _] = press(KeyCode::BackTab, KeyModifiers::SHIFT);
    assert_eq!(
        (&down["key"], &down["modifiers"]),
        (&json!("Tab"), &json!(8))
    );
    let [down, _] = press(KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(down["windowsVirtualKeyCode"], 13);
    assert!(key_messages(KeyEvent::new(KeyCode::Null, KeyModifiers::NONE)).is_none());
}

#[test]
fn a_profile_in_use_by_a_running_browser_is_left_to_it() {
    let dir = crate::test_support::dir("browser-profile");
    let profile = dir.join("project");
    assert_eq!(free_profile(&profile), profile);
    std::fs::create_dir_all(&profile).unwrap();
    let lock = profile.join("SingletonLock");
    std::os::unix::fs::symlink(format!("host-{}", std::process::id()), &lock).unwrap();
    assert_eq!(
        free_profile(&profile),
        dir.join("project-2"),
        "this process has it"
    );
    std::fs::remove_file(&lock).unwrap();
    std::os::unix::fs::symlink("host-999999999", &lock).unwrap();
    assert_eq!(free_profile(&profile), profile, "a browser killed left it");
}

/// Feeds the browser what it says until `done`, drawing what it shows. Fails after 15 s.
fn pump(browser: &mut Browser, rx: &Receiver<Event>, done: impl Fn(&mut Browser) -> bool) {
    let mut screen = Terminal::new(TestBackend::new(80, 24)).unwrap();
    let end = Instant::now() + Duration::from_secs(15);
    while !done(browser) {
        assert!(
            Instant::now() < end,
            "timed out at {}: pages {:?}, given {:?}, picture {:?}, asks {:?}",
            browser.address,
            browser.pages,
            browser.given,
            browser.picture,
            browser.asks
        );
        if let Ok(Event::Live { id, message }) = rx.recv_timeout(Duration::from_millis(100)) {
            browser.on_message(id, &message);
        }
        let area = Rect::new(0, 0, 80, 24);
        screen
            .draw(|frame| browser.draw(frame, area, true, false))
            .unwrap();
    }
}

/// The real browser: a page loads and sends pictures, a click on it lands, and its `confirm()`
/// asks and takes the answer. Skips when no browser is installed.
#[test]
fn a_real_browser_shows_a_page_that_takes_clicks_and_asks() {
    let Some(program) = installed() else {
        return eprintln!("skipped: no Chrome or Chromium");
    };
    let dir = crate::test_support::dir("browser-real");
    // A file: a page at a data: address can't change its own address.
    let html = "<body style=margin:0><button style=width:100vw;height:100vh \
                onclick=\"location.hash=confirm('Sure?')?'yes':'no'\">Go</button>";
    std::fs::write(dir.join("page.html"), html).unwrap();
    let page = file_address(&dir.join("page.html"));
    let (tx, rx) = sync_channel(64);
    let mut browser = Browser::start(&program, &dir.join("profile"), &dir, page, tx).unwrap();
    pump(&mut browser, &rx, |browser| browser.shows_picture());
    let click = |browser: &mut Browser, kind| {
        let mouse = MouseEvent {
            kind,
            column: 40,
            row: 12,
            modifiers: KeyModifiers::NONE,
        };
        browser.mouse(mouse, (400.0, 250.0));
    };
    click(&mut browser, MouseEventKind::Down(MouseButton::Left));
    click(&mut browser, MouseEventKind::Up(MouseButton::Left));
    pump(&mut browser, &rx, |browser| !browser.asks.is_empty());
    assert_eq!(browser.next_ask(), Some(Ask::Confirm("Sure?".into())));
    browser.answer(Some(""));
    pump(&mut browser, &rx, |browser| {
        browser.address.ends_with("#yes")
    });

    // A key that isn't one of Kalipso's goes to the page.
    let enter = KeyEvent {
        kind: KeyEventKind::Press,
        ..KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)
    };
    browser.key(enter, "");
    pump(&mut browser, &rx, |browser| !browser.asks.is_empty());
    assert_eq!(
        browser.next_ask(),
        Some(Ask::Confirm("Sure?".into())),
        "Enter on the button"
    );
    browser.answer(None);
    pump(&mut browser, &rx, |browser| {
        browser.address.ends_with("#no")
    });

    // At a phone's size, a click is a tap, which the page takes as a click too.
    browser.press(Button::Size(1));
    pump(&mut browser, &rx, |browser| {
        browser.given.is_some_and(|given| given.touch) && browser.shows_picture()
    });
    click(&mut browser, MouseEventKind::Down(MouseButton::Left));
    click(&mut browser, MouseEventKind::Up(MouseButton::Left));
    pump(&mut browser, &rx, |browser| !browser.asks.is_empty());
    assert_eq!(
        browser.next_ask(),
        Some(Ask::Confirm("Sure?".into())),
        "tapped"
    );
    drop(browser);
}

/// A tap at a phone's size lands where pointed, on a page laid out wider, which the phone zooms
/// out as phones do. Skips when no browser is installed.
#[test]
fn taps_land_where_pointed_on_a_page_a_phone_zooms_out() {
    let Some(program) = installed() else {
        return eprintln!("skipped: no Chrome or Chromium");
    };
    let dir = crate::test_support::dir("browser-tap");
    // No viewport tag: laid out 980 pixels wide. Its address tells where a click came.
    let html = "<body style='margin:0;height:3000px'><script>addEventListener('click', e => \
                history.replaceState(null, '', '#' + e.clientX + ',' + e.clientY))</script>";
    std::fs::write(dir.join("tap.html"), html).unwrap();
    let page = file_address(&dir.join("tap.html"));
    let (tx, rx) = sync_channel(64);
    let mut browser = Browser::start(&program, &dir.join("profile"), &dir, page, tx).unwrap();
    browser.size = 1;
    pump(&mut browser, &rx, |browser| {
        browser.shows_picture() && browser.zoom < 0.5
    });
    let (at, (cell_width, cell_height)) = (browser.at, media::cell_size());
    // Three quarters across and down the cells it's drawn in.
    let pixel = |cells: u16, start: u16, size: u16| f64::from(start * size + cells * size * 3 / 4);
    let at = (
        pixel(at.width, at.x, cell_width),
        pixel(at.height, at.y, cell_height),
    );
    let (x, y) = browser.point(at).unwrap();
    for kind in [
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
    ] {
        let mouse = MouseEvent {
            kind,
            column: 0,
            row: 0,
            modifiers: KeyModifiers::NONE,
        };
        browser.mouse(mouse, at);
    }
    pump(&mut browser, &rx, |browser| browser.address.contains('#'));
    let landed = browser.address.rsplit('#').next().unwrap().to_owned();
    let (landed_x, landed_y) = landed.split_once(',').unwrap();
    let (landed_x, landed_y): (f64, f64) = (landed_x.parse().unwrap(), landed_y.parse().unwrap());
    assert!(x > 500.0, "in the page's own pixels: {x}");
    assert!(
        (landed_x - x).abs() < 2.0 && (landed_y - y).abs() < 2.0,
        "{landed} vs {x},{y}"
    );
}
