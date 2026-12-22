//! Unit tests for `src/ui/modal.rs`. Compiled as its `tests` module through the `#[path]` there, so
//! they reach private items.

use super::*;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer as Screen;

/// Draws `modal` on a `width` by `height` screen, with nothing set and no tabs or tiles.
fn draw(
    modal: &Modal,
    anchor: Option<Rect>,
    width: u16,
    height: u16,
) -> (Screen, Rect, TabHits, Option<(u16, u16)>) {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    let mut out = Default::default();
    terminal
        .draw(|frame| out = draw_modal(frame, modal, anchor, &|_, _| None, [None, None], None))
        .unwrap();
    let buffer = terminal.backend().buffer().clone();
    let position = terminal.get_cursor_position().ok().map(|p| (p.x, p.y));
    (buffer, out.0, out.1, position)
}

fn row(screen: &Screen, y: u16) -> String {
    (0..screen.area.width)
        .map(|x| screen[(x, y)].symbol())
        .collect::<String>()
        .trim_end()
        .to_owned()
}

fn screen_text(screen: &Screen) -> String {
    (0..screen.area.height)
        .map(|y| row(screen, y))
        .collect::<Vec<_>>()
        .join("\n")
}

fn items(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

#[test]
fn an_input_starts_with_its_value_selected_so_typing_replaces_it() {
    let Modal::Input { title, input, then } = Modal::input("Rename", "old.txt", Then::Find) else {
        panic!("an input");
    };
    assert_eq!(title, "Rename");
    assert_eq!(input.text(), "old.txt");
    let (start, end) = input.selection().expect("all of it selected");
    assert_eq!((start.line, start.col, end.line, end.col), (0, 0, 0, 7));
    assert!(matches!(then, Then::Find));

    let Modal::Input { input, .. } = Modal::input("New file", "", Then::Find) else {
        panic!("an input");
    };
    assert_eq!(input.text(), "");
    assert_eq!(input.selection(), None, "nothing to select");
}

#[test]
fn a_pick_shows_every_item_in_order_and_a_popover_keeps_its_button() {
    let Modal::Pick {
        items: all,
        filter,
        shown,
        selected,
        anchor,
        ..
    } = Modal::pick("Open", items(&["a", "b", "c"]), Then::OpenFile)
    else {
        panic!("a pick");
    };
    assert_eq!(all, ["a", "b", "c"]);
    assert_eq!(
        (filter.as_str(), shown, selected, anchor),
        ("", vec![0, 1, 2], 0, None)
    );

    let button = Rect::new(10, 20, 8, 1);
    let modal = Modal::popover(Popover::Git, "Git".into(), items(&["x"]), Some(button));
    let Modal::Pick { then, anchor, .. } = modal else {
        panic!("a pick");
    };
    assert!(matches!(then, Then::Popover(Popover::Git)));
    assert_eq!(anchor, Some(button));
}

#[test]
fn fuzzy_scores_favour_runs_word_starts_file_names_and_short_items() {
    assert_eq!(fuzzy_score("anything", ""), Some(0), "no query matches all");
    assert_eq!(fuzzy_score("", "a"), None);
    assert_eq!(fuzzy_score("abc", "abcd"), None, "every letter must appear");
    let score = |item, query| fuzzy_score(item, query).unwrap();
    assert!(
        score("main.rs", "main") > score("m_a_i_n.rs", "main"),
        "a run beats gaps"
    );
    assert!(
        score("src/main.rs", "main") > score("main/src.rs", "main"),
        "the file name beats a folder"
    );
    assert!(
        score("src/main.rs", "rs") > score("src/main.rsx.long", "rs"),
        "the shorter of two alike"
    );
    assert!(score("x-ray", "r") > score("xray", "r"), "a word start");
    assert_eq!(
        score("ABC", "abc"),
        score("abc", "ABC"),
        "case doesn't count"
    );
    // Exact sums: a, then b in a run, at the start of a word, in the file name.
    // a: 1 + 6 (start); b: 1 + 4 (run); in the name: +40. Then ×16 − 2 letters.
    assert_eq!(score("ab", "ab"), (1 + 6 + 1 + 4 + 40) * 16 - 2);
}

#[test]
fn rank_keeps_ties_in_their_order_and_drops_what_does_not_match() {
    let names = items(&["b.rs", "a.rs", "c.md", "d.rs"]);
    assert_eq!(rank(&names, "rs"), [0, 1, 3], "equal scores stay in order");
    assert_eq!(rank(&names, "md"), [2]);
    assert!(rank(&names, "zz").is_empty());
    assert!(rank(&[], "a").is_empty());
}

#[test]
fn ago_rounds_down_to_the_largest_unit() {
    assert_eq!(ago(0.0), "0 min");
    assert_eq!(ago(59.9), "0 min");
    assert_eq!(ago(3599.0), "59 min");
    assert_eq!(ago(3600.0), "1 h");
    assert_eq!(ago(23.0 * 3600.0 + 3599.0), "23 h");
    assert_eq!(ago(24.0 * 3600.0), "1 d");
    assert_eq!(ago(364.0 * 86400.0), "364 d");
    assert_eq!(ago(365.0 * 86400.0), "1 y");
    assert_eq!(ago(10.0 * 365.0 * 86400.0), "10 y");
}

#[test]
fn a_popup_opens_above_a_button_low_on_the_screen_and_below_one_high_up() {
    let screen = Rect::new(0, 0, 100, 40);
    let footer = Rect::new(10, 39, 6, 1);
    assert_eq!(beside(footer, 30, 10, screen), Rect::new(10, 29, 30, 10));
    let header = Rect::new(10, 0, 6, 1);
    assert_eq!(beside(header, 30, 10, screen), Rect::new(10, 1, 30, 10));
    // Near the right edge it moves left to fit.
    let right = Rect::new(95, 39, 4, 1);
    assert_eq!(beside(right, 30, 10, screen).x, 70);
    // Taller than the room it has, it shrinks.
    assert_eq!(beside(footer, 30, 100, screen), Rect::new(10, 0, 30, 39));
    assert_eq!(beside(header, 30, 100, screen), Rect::new(10, 1, 30, 39));
    // Wider than the screen, it starts at its left edge.
    assert_eq!(beside(footer, 200, 5, screen).x, 0);
    // On a screen that doesn't start at 0, it stays on it.
    let offset = Rect::new(5, 5, 50, 20);
    assert_eq!(
        beside(Rect::new(0, 24, 2, 1), 10, 4, offset),
        Rect::new(5, 20, 10, 4)
    );
}

#[test]
fn rows_with_keys_are_drawn_wider_for_their_keycap() {
    assert_eq!(row_width("Save  Ctrl+S", true), 4 + 2 + 6 + 3);
    assert_eq!(
        row_width("Save  Ctrl+S", false),
        12,
        "as text without keycaps"
    );
    assert_eq!(row_width("Quit", true), 4, "no keys, no keycap");
    assert_eq!(
        row_width("Ünïcödé  é", true),
        7 + 2 + 1 + 3,
        "by columns, not bytes"
    );

    let [gap, cap, end] = keycap_spans("Ctrl+S", 10, 30);
    assert_eq!(cap.content, " Ctrl+S ");
    assert_eq!(
        gap.content.len(),
        30 - 10 - 8 - 1,
        "the keycap ends one before the edge"
    );
    assert_eq!(end.content, " ");
    assert_eq!(cap.style.bg, Some(Color::DarkGray));
    let [gap, ..] = keycap_spans("Ctrl+S", 28, 30);
    assert_eq!(gap.content, "  ", "never closer than two spaces");
}

#[test]
fn rises_are_green_and_falls_red_in_popover_rows() {
    let spans = item_spans("Gold ▲1.20% ▼0.50% x");
    let text: Vec<&str> = spans.iter().map(|s| s.content.as_ref()).collect();
    assert_eq!(text, ["Gold ", "▲1.20% ", "▼0.50% ", "x"]);
    assert_eq!(spans[0].style, Style::new());
    assert_eq!(spans[1].style.fg, Some(theme::RISE));
    assert_eq!(spans[2].style.fg, Some(theme::FALL));
    assert!(item_spans("").is_empty());
}

#[test]
fn a_confirm_and_a_wait_say_their_keys_inside_in_the_middle_of_a_dimmed_screen() {
    let confirm = Modal::Confirm {
        title: "Delete a.txt?".into(),
        then: Then::Quit,
    };
    let (screen, area, hits, _) = draw(&confirm, None, 80, 24);
    assert_eq!(
        area,
        Rect::new(18, 7, 44, 3),
        "44 wide at least, a third of the way down"
    );
    assert!(row(&screen, 7).contains(" Delete a.txt? "));
    assert_eq!(row(&screen, 8).trim(), format!("│{:<42}│", "y yes    n no"));
    assert!(hits.0.is_empty());
    assert!(
        screen[(0, 0)].modifier.contains(Modifier::DIM),
        "what's behind fades"
    );
    assert!(
        !screen[(20, 8)].modifier.contains(Modifier::DIM),
        "the popup doesn't"
    );

    let wait = Modal::Wait("Pushing".into());
    let (screen, ..) = draw(&wait, None, 80, 24);
    assert!(screen_text(&screen).contains("Esc to keep working while it carries on."));
}

#[test]
fn an_input_shows_its_text_and_cursor_and_its_keys_on_the_border() {
    let mut modal = Modal::input("Go to line", "42", Then::GoToLine);
    if let Modal::Input { input, .. } = &mut modal {
        // Move off the selection to the end, as typing would leave it.
        input.edit_key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE), 1, "");
    }
    let (screen, area, _, cursor) = draw(&modal, None, 60, 20);
    assert_eq!(area, Rect::new(8, 5, 44, 3));
    assert!(row(&screen, 6).starts_with("        │42"));
    assert_eq!(cursor, Some((9 + 2, 6)), "after the 2");
    assert!(row(&screen, 7).contains("Enter ok  Esc cancel"));
}

#[test]
fn a_long_input_scrolls_to_keep_the_cursor_in_view() {
    let long = "x".repeat(100) + "END";
    let mut modal = Modal::input("Name", &long, Then::Find);
    if let Modal::Input { input, .. } = &mut modal {
        input.edit_key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE), 1, "");
    }
    let (screen, area, _, cursor) = draw(&modal, None, 60, 20);
    let inside = row(&screen, area.y + 1);
    assert!(inside.contains("END"), "the end is in view: {inside}");
    let (x, _) = cursor.unwrap();
    assert_eq!(
        x,
        area.right() - 2,
        "the cursor sits on the last column inside"
    );
}

#[test]
fn a_pick_lists_its_rows_under_the_filter_and_scrolls_to_the_selected() {
    let names: Vec<String> = (0..30).map(|i| format!("file-{i:02}")).collect();
    let mut modal = Modal::pick("Open", names, Then::OpenFile);
    let (screen, area, hits, cursor) = draw(&modal, None, 80, 40);
    // 14 rows and the filter, between borders.
    assert_eq!(area.height, 3 + 15);
    assert!(row(&screen, area.y + 1).contains("filter:"));
    assert!(row(&screen, area.y + 2).contains("file-00"));
    assert_eq!(
        hits.0.len(),
        15,
        "one hit per row that fits under the filter"
    );
    assert_eq!(hits.at(area.x + 3, area.y + 2), Some(0));
    assert_eq!(
        cursor,
        Some((area.x + 1 + 8, area.y + 1)),
        "after \"filter: \""
    );
    let selected = &screen[(area.x + 2, area.y + 2)];
    // Not the accent itself: the theme tests change it for a moment.
    assert_ne!(selected.bg, Color::Reset, "the selected row is lit");

    if let Modal::Pick {
        selected, filter, ..
    } = &mut modal
    {
        *selected = 20;
        *filter = "fi".into();
    }
    let (screen, _, hits, cursor) = draw(&modal, None, 80, 40);
    let text = screen_text(&screen);
    assert!(
        text.contains("file-20") && !text.contains("file-05"),
        "{text}"
    );
    assert_eq!(
        hits.0.last().map(|(row, _)| *row),
        Some(20),
        "rows keep their index"
    );
    assert_eq!(
        cursor.unwrap().0,
        area.x + 1 + 8 + 2,
        "after the typed filter"
    );
}

#[test]
fn a_pick_with_no_match_says_so() {
    let mut modal = Modal::pick("Open", items(&["a"]), Then::OpenFile);
    if let Modal::Pick { shown, filter, .. } = &mut modal {
        shown.clear();
        *filter = "zz".into();
    }
    let (screen, area, hits, _) = draw(&modal, None, 80, 24);
    assert!(row(&screen, area.y + 2).contains("(no matches)"));
    assert!(hits.0.is_empty());
}

#[test]
fn f1_draws_each_commands_keys_as_a_keycap_on_the_right() {
    let modal = Modal::pick(
        "Commands",
        items(&["Save  Ctrl+S", "Quit  Ctrl+Q", "Plain"]),
        Then::Command,
    );
    let (screen, area, ..) = draw(&modal, None, 80, 24);
    let saved = row(&screen, area.y + 2);
    assert!(
        saved.contains("Save") && saved.contains(" Ctrl+S "),
        "{saved}"
    );
    let cap = saved.find("Ctrl+S").unwrap();
    assert!(cap > 30, "on the right: {saved}");
    assert!(row(&screen, area.y + 4).contains("Plain"));

    // A pick that isn't F1's shows its rows as they are.
    let modal = Modal::pick("Files", items(&["a  b"]), Then::OpenFile);
    let (screen, area, ..) = draw(&modal, None, 80, 24);
    assert!(row(&screen, area.y + 2).contains("│a  b"));
}

#[test]
fn a_popup_on_a_tiny_screen_draws_no_more_than_fits() {
    let modal = Modal::pick("Open", items(&["a", "b"]), Then::OpenFile);
    let (_, area, hits, _) = draw(&modal, None, 10, 2);
    assert_eq!(
        area,
        Rect::new(0, 0, 10, 2),
        "the whole screen, which has no inside"
    );
    assert!(hits.0.is_empty());
    let (_, area, ..) = draw(&modal, None, 1, 1);
    assert_eq!(area.width, 1);
}

/// Draws a popover with `is_set`, `tabs` and `tiles`.
fn draw_pop(
    modal: &Modal,
    is_set: &dyn Fn(usize, &str) -> Option<bool>,
    tabs: [TabRow; 2],
    tiles: Option<&[Tile]>,
    (width, height): (u16, u16),
) -> (Screen, Rect, TabHits, [TabHits; 2]) {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    let mut out = Default::default();
    terminal
        .draw(|frame| out = draw_modal(frame, modal, None, is_set, tabs, tiles))
        .unwrap();
    let screen = terminal.backend().buffer().clone();
    (screen, out.0, out.1, out.2)
}

#[test]
fn a_popover_sits_on_its_button_ticks_settings_and_keeps_the_screen_bright() {
    let button = Rect::new(4, 23, 6, 1);
    let rows = items(&["Dark", "Light", "Solarized"]);
    let modal = Modal::popover(Popover::Theme, "Theme".into(), rows, Some(button));
    let (screen, area, hits, tabs) = draw_pop(
        &modal,
        &|index, _| Some(index == 1),
        [None, None],
        None,
        (80, 24),
    );
    assert_eq!(
        area,
        Rect::new(4, 18, 24, 5),
        "24 wide at least, right above the button"
    );
    assert_eq!(row(&screen, 19), "    │  Dark                │");
    assert_eq!(
        row(&screen, 20),
        "    │✓ Light               │",
        "the setting that's on"
    );
    assert_eq!(hits.at(6, 21), Some(2));
    assert!(tabs.iter().all(|t| t.0.is_empty()));
    assert!(
        !screen[(0, 0)].modifier.contains(Modifier::DIM),
        "nothing fades"
    );
}

#[test]
fn a_popover_with_keys_shows_keycaps_and_one_with_a_filter_says_it() {
    let rows = items(&["Commit  c", "Compare  b"]);
    let mut modal = Modal::popover(Popover::Git, "Git".into(), rows, None);
    if let Modal::Pick { filter, .. } = &mut modal {
        *filter = "co".into();
    }
    let (screen, area, ..) = draw_pop(&modal, &|_, _| None, [None, None], None, (80, 24));
    let commit = row(&screen, area.y + 1);
    assert!(
        commit.contains("Commit") && commit.contains(" c "),
        "{commit}"
    );
    assert!(
        row(&screen, area.bottom() - 1).contains(" filter: co "),
        "the filter on the bottom border"
    );
    // A settings popover shows the same text as it is.
    let rows = items(&["Commit  c"]);
    let modal = Modal::popover(Popover::Theme, "Theme".into(), rows, None);
    let (screen, area, ..) = draw_pop(&modal, &|_, _| None, [None, None], None, (80, 24));
    assert!(row(&screen, area.y + 1).contains("Commit  c"));
}

#[test]
fn a_popover_with_nothing_to_show_says_nothing_matches() {
    let mut modal = Modal::popover(Popover::Skills, "Skills".into(), items(&["a"]), None);
    if let Modal::Pick { shown, .. } = &mut modal {
        shown.clear();
    }
    let (screen, area, hits, _) = draw_pop(&modal, &|_, _| None, [None, None], None, (80, 24));
    assert_eq!(area.height, 3, "one row");
    assert!(row(&screen, area.y + 1).contains("nothing matches"));
    assert!(hits.0.is_empty());
}

#[test]
fn a_popover_scrolls_past_eighteen_rows_to_the_selected_one() {
    let rows: Vec<String> = (0..40).map(|i| format!("row {i}")).collect();
    let mut modal = Modal::popover(Popover::Markets, "Markets".into(), rows, None);
    if let Modal::Pick { selected, .. } = &mut modal {
        *selected = 30;
    }
    let (screen, area, hits, _) = draw_pop(&modal, &|_, _| None, [None, None], None, (80, 30));
    assert_eq!(area.height, 18 + 2);
    assert_eq!(hits.0.len(), 18);
    assert_eq!(hits.0.first().unwrap().0, 13, "the first row shown");
    assert!(
        row(&screen, area.bottom() - 2).contains("row 30"),
        "the selected at the bottom"
    );
}

#[test]
fn a_popovers_tab_rows_go_above_and_below_its_list_and_take_clicks() {
    let top = items(&["Repo", "Machine", "Kalipso"]);
    let bottom = items(&["1D", "1W"]);
    let modal = Modal::popover(Popover::Markets, "Markets".into(), items(&["a", "b"]), None);
    let (screen, area, hits, tabs) = draw_pop(
        &modal,
        &|_, _| None,
        [Some((&top, 1)), Some((&bottom, 0))],
        None,
        (80, 30),
    );
    assert_eq!(
        area.height,
        2 + 2 + 2,
        "two rows and two tab rows inside the borders"
    );
    assert!(row(&screen, area.y + 1).contains(" Repo  Machine  Kalipso "));
    assert!(row(&screen, area.y + 2).contains("a"));
    assert!(row(&screen, area.bottom() - 2).contains(" 1D  1W "));
    assert_eq!(tabs[0].0.len(), 3);
    assert_eq!(tabs[1].0.len(), 2);
    let machine = tabs[0].rect(1).unwrap();
    assert_eq!(machine.y, area.y + 1);
    assert_eq!(
        hits.at(area.x + 3, area.y + 2),
        Some(0),
        "rows under the top tabs"
    );
}

#[test]
fn the_stats_popover_lays_its_tiles_out_three_a_row_and_waits_for_them() {
    let modal = Modal::popover(Popover::Stats, "Stats".into(), Vec::new(), None);
    let (screen, area, ..) = draw_pop(&modal, &|_, _| None, [None, None], Some(&[]), (80, 30));
    assert_eq!(area.width, 3 * 20 + 2, "room for three a row");
    assert_eq!(area.height, 2 * 8 + 2, "and for two rows before they come");
    assert!(row(&screen, area.y + 1).contains("Measuring..."));

    let tile = |title, value: &str| Tile {
        title,
        value: value.into(),
        detail: "of 8".into(),
        history: vec![1, 2, 3, 4],
        ..Tile::default()
    };
    let tiles = [
        tile("CPU", "12%"),
        tile("Memory", "3 GB"),
        tile("Disk", "40%"),
    ];
    let (screen, area, ..) = draw_pop(&modal, &|_, _| None, [None, None], Some(&tiles), (80, 30));
    let titles = row(&screen, area.y + 1);
    assert!(
        titles.contains(" CPU ") && titles.contains(" Memory ") && titles.contains(" Disk "),
        "{titles}"
    );
    let values = row(&screen, area.y + 2);
    assert!(
        values.contains("12%") && values.contains("of 8"),
        "{values}"
    );
    // On a narrow screen they go one a row.
    let (_, area, ..) = draw_pop(&modal, &|_, _| None, [None, None], Some(&tiles), (30, 40));
    assert_eq!(area.width, 22);
}

#[test]
fn a_tile_of_lines_shows_its_text_instead_of_bars() {
    let modal = Modal::popover(Popover::Stats, "Stats".into(), Vec::new(), None);
    let tiles = [Tile {
        title: "Top",
        value: "3".into(),
        lines: vec!["cargo".into(), "rustc".into()],
        ..Tile::default()
    }];
    let (screen, area, ..) = draw_pop(&modal, &|_, _| None, [None, None], Some(&tiles), (80, 30));
    let text = screen_text(&screen);
    assert!(text.contains("cargo") && text.contains("rustc"), "{text}");
    assert!(row(&screen, area.y + 2).contains('3'));
}

fn quote(chart: Vec<(f64, f64)>, change: f64) -> Quote {
    Quote {
        label: "GOLD",
        symbol: "GC=F",
        name: "Gold",
        category: "Metals",
        price: 2000.0,
        decimals: 2,
        change,
        open: true,
        chart,
    }
}

/// Draws the Markets chart beside a popover at `popover` on an 120 by 30 screen.
fn chart(quote: &Quote, popover: Rect) -> Screen {
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
    terminal
        .draw(|frame| {
            draw_chart(
                frame,
                quote,
                "1D",
                popover,
                Rect {
                    height: 1,
                    ..popover
                },
            )
        })
        .unwrap();
    terminal.backend().buffer().clone()
}

#[test]
fn the_markets_chart_opens_on_the_roomier_side_with_its_change_and_range() {
    let line = vec![(0.0, 1990.0), (1800.0, 2000.0), (7200.0, 2010.0)];
    let popover = Rect::new(2, 10, 30, 15);
    let screen = chart(&quote(line.clone(), 1.0), popover);
    let title = row(&screen, 9);
    assert!(title.contains("Gold · 1D ▲1.00%"), "to the right: {title}");
    let text = screen_text(&screen);
    assert!(text.contains("2 h ago") && text.contains("now"), "{text}");
    assert!(
        text.contains("1,990.00") && text.contains("2,010.00"),
        "{text}"
    );
    assert_eq!(
        screen[(32, 9)].symbol(),
        "╭",
        "its border starts by the popover"
    );

    // A popover on the right gets its chart on the left.
    let popover = Rect::new(80, 10, 30, 15);
    let screen = chart(&quote(line, -1.0), popover);
    let title = row(&screen, 9);
    let at = title.find("Gold").unwrap();
    assert!(at < 80, "{title}");
    assert!(title.contains("▼1.00%"));
}

#[test]
fn a_flat_or_single_point_chart_and_one_with_no_room_are_handled() {
    let popover = Rect::new(2, 10, 30, 15);
    let screen = chart(&quote(vec![(0.0, 5.0)], 0.0), popover);
    assert_eq!(screen_text(&screen).trim(), "", "one point is not a line");

    let screen = chart(&quote(vec![(0.0, 5.0), (60.0, 5.0)], 0.0), popover);
    let text = screen_text(&screen);
    assert!(text.contains("Gold · 1D 0.00%"), "{text}");
    assert!(
        text.contains("4.95") && text.contains("5.05"),
        "a flat line gets room: {text}"
    );

    let wide = Rect::new(0, 10, 100, 15);
    let screen = chart(&quote(vec![(0.0, 1.0), (60.0, 2.0)], 1.0), wide);
    assert_eq!(screen_text(&screen).trim(), "", "no room beside it");
}
