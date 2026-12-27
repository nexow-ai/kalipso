//! Unit tests for `src/ui/start.rs`. Compiled as its `tests` module through the `#[path]` there, so
//! they reach private items.

use super::*;
use crossterm::event::KeyModifiers;
use ratatui::Terminal;
use ratatui::backend::TestBackend;

fn rows() -> Vec<Row> {
    vec![
        Row::heading("Start"),
        Row::command("Find a file", "Find a file by name"),
        Row::new("a.rs", "M", Act::Open("a.rs".into())),
        Row::heading("Learn"),
        Row::link("Find and read").unwrap(),
    ]
}

fn draw(start: &mut Start, rows: Vec<Row>, width: u16, height: u16) -> Vec<String> {
    let mut screen = Terminal::new(TestBackend::new(width, height)).unwrap();
    screen
        .draw(|frame| start.draw(frame, frame.area(), rows, true))
        .unwrap();
    let buffer = screen.backend().buffer();
    (0..height)
        .map(|y| (0..width).map(|x| buffer[(x, y)].symbol()).collect())
        .collect()
}

fn press(start: &mut Start, code: KeyCode) -> Option<Act> {
    start.key(KeyEvent::new(code, KeyModifiers::NONE))
}

#[test]
fn it_lists_what_to_do_under_headings_with_keys_and_notes() {
    let mut start = Start::default();
    let lines = draw(&mut start, rows(), 62, 6);
    let lines: Vec<&str> = lines.iter().map(|line| line.trim()).collect();
    assert_eq!(lines[0], "Start");
    assert!(lines[1].starts_with("Find a file") && lines[1].ends_with("Ctrl+P"));
    assert!(lines[2].starts_with("a.rs") && lines[2].ends_with('M'));
    assert_eq!(lines[3], "", "a gap before the next heading");
    assert_eq!(lines[4], "Learn");
    assert!(lines[5].starts_with("Find and read") && lines[5].ends_with("Tutorial"));
}

#[test]
fn the_arrows_skip_headings_and_enter_and_clicks_act() {
    let mut start = Start::default();
    draw(&mut start, rows(), 62, 6);
    let find = Some(Act::Command("Find a file by name"));
    assert_eq!(press(&mut start, KeyCode::Enter), find, "the first row");
    press(&mut start, KeyCode::Up);
    assert_eq!(press(&mut start, KeyCode::Enter), find, "no further up");
    press(&mut start, KeyCode::Down);
    press(&mut start, KeyCode::Down);
    let link = Act::Link("https://kalipso.sh/tutorials/find-and-read/");
    assert_eq!(press(&mut start, KeyCode::Enter), Some(link.clone()));
    press(&mut start, KeyCode::Home);
    assert_eq!(press(&mut start, KeyCode::Enter), find);
    press(&mut start, KeyCode::End);
    assert_eq!(press(&mut start, KeyCode::Enter), Some(link));

    let click = MouseEventKind::Down(MouseButton::Left);
    assert_eq!(start.mouse(click, 5, 2), Some(Act::Open("a.rs".into())));
    assert_eq!(start.mouse(click, 5, 0), None, "a heading");
    assert_eq!(start.mouse(click, 5, 3), None, "a gap");
}

#[test]
fn the_picked_row_stays_picked_as_others_come_and_go() {
    let mut start = Start::default();
    draw(&mut start, rows(), 62, 6);
    press(&mut start, KeyCode::Down);
    let mut more = rows();
    more.insert(1, Row::new("Run a task…", "", Act::Task));
    draw(&mut start, more, 62, 7);
    let picked = press(&mut start, KeyCode::Enter);
    assert_eq!(picked, Some(Act::Open("a.rs".into())));
    // Gone, the first takes its place.
    let mut fewer = rows();
    fewer.remove(2);
    draw(&mut start, fewer, 62, 6);
    let picked = press(&mut start, KeyCode::Enter);
    assert_eq!(picked, Some(Act::Command("Find a file by name")));
}

#[test]
fn hovering_lights_a_row_and_says_when_to_draw() {
    let mut start = Start::default();
    draw(&mut start, rows(), 62, 6);
    assert!(start.hover(5, 2));
    assert!(!start.hover(6, 2), "the same row");
    assert!(start.hover(5, 3), "off it");
    let picked = press(&mut start, KeyCode::Enter);
    assert_eq!(picked, Some(Act::Open("a.rs".into())), "still picked");
}

#[test]
fn a_short_or_narrow_pane_scrolls_to_the_picked_row_and_never_panics() {
    let mut start = Start::default();
    draw(&mut start, rows(), 62, 3);
    press(&mut start, KeyCode::End);
    let lines = draw(&mut start, rows(), 62, 3);
    assert!(lines.iter().any(|line| line.contains("Find and read")));
    for (width, height) in [(1, 1), (3, 2), (9, 5), (0, 0), (200, 60)] {
        draw(&mut start, rows(), width, height);
    }
    assert_eq!(press(&mut Start::default(), KeyCode::Down), None);
}
