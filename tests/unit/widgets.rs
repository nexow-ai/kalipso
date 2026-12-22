//! Unit tests for `src/ui/widgets.rs`. Compiled as its `tests` module through the `#[path]`
//! there, so they reach private items. `tab_line`'s crowding and marks are tested in app.rs.

use super::*;

fn text(line: &Line) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

fn titles(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

#[test]
fn hits_find_the_tab_under_a_cell_and_where_a_tab_is() {
    let hits = TabHits(vec![(0, Rect::new(2, 1, 4, 1)), (5, Rect::new(6, 1, 3, 1))]);
    assert_eq!(hits.at(2, 1), Some(0), "its first column");
    assert_eq!(hits.at(5, 1), Some(0), "its last column");
    assert_eq!(hits.at(6, 1), Some(5), "the next one starts right after");
    assert_eq!(hits.at(9, 1), None, "past the last");
    assert_eq!(hits.at(3, 0), None, "another row");
    assert_eq!(hits.rect(5), Some(Rect::new(6, 1, 3, 1)));
    assert_eq!(hits.rect(1), None);
    assert_eq!(TabHits::default().at(0, 0), None);
}

#[test]
fn a_second_click_on_the_same_thing_is_a_double_click_and_a_third_starts_again() {
    let mut clicks = Clicks::default();
    assert!(!clicks.double("a"), "the first click");
    assert!(clicks.double("a"), "the same again, at once");
    assert!(!clicks.double("a"), "a third click starts over");
    assert!(clicks.double("a"), "and the fourth is a double again");
    assert!(!clicks.double("b"), "another target");
    assert!(!clicks.double("a"), "back to the first is a first click");

    let mut slow = Clicks::default();
    assert!(!slow.double(1));
    std::thread::sleep(Duration::from_millis(520));
    assert!(!slow.double(1), "half a second later is two clicks");
}

#[test]
fn a_tab_row_that_fits_has_every_tab_and_no_dots() {
    let names = titles(&["main.rs", "lib.rs"]);
    let (line, hits) = tab_line(&names, &[], 1, Rect::new(3, 7, 40, 1));
    assert_eq!(text(&line), " main.rs  lib.rs ");
    assert_eq!(
        hits.0,
        [(0, Rect::new(3, 7, 9, 1)), (1, Rect::new(12, 7, 8, 1))]
    );
    assert_eq!(
        line.spans[1].style.bg,
        Some(Color::Gray),
        "the active tab is lit"
    );
    assert_eq!(line.spans[0].style.bg, None);

    let (line, hits) = tab_line(&[], &[], 0, Rect::new(0, 0, 40, 1));
    assert_eq!(text(&line), "", "no tabs, nothing");
    assert!(hits.0.is_empty());
}

#[test]
fn a_tab_row_with_no_room_shows_only_what_fits_and_never_panics() {
    let names = titles(&["alpha", "beta", "gamma"]);
    for width in 0..30 {
        for active in 0..names.len() {
            let (line, hits) = tab_line(&names, &[], active, Rect::new(0, 0, width, 1));
            let drawn: usize = line.spans.iter().map(|span| span.width()).sum();
            // A tab wider than the row still shows when it's the active one.
            assert!(
                drawn <= (width as usize).max(" alpha ".len() + 1),
                "{width} wide, tab {active}: {:?}",
                text(&line)
            );
            for (index, rect) in &hits.0 {
                assert!(*index < names.len() + 1);
                assert_eq!(rect.height, 1);
            }
        }
    }
    let (line, _) = tab_line(&names, &[], 2, Rect::new(0, 0, 10, 1));
    assert_eq!(text(&line), "… gamma ", "the active one stays in view");
}

#[test]
fn an_empty_mark_is_no_mark_and_one_with_its_own_ground_keeps_it_when_active() {
    let names = titles(&["a", "b"]);
    let marks = [
        Span::raw(""),
        Span::styled("●", Style::new().fg(Color::Black).bg(Color::Yellow)),
    ];
    let (line, hits) = tab_line(&names, &marks, 1, Rect::new(0, 0, 20, 1));
    assert_eq!(text(&line), " a  b ● ");
    assert_eq!(
        hits.rect(0),
        Some(Rect::new(0, 0, 3, 1)),
        "no room kept for an empty mark"
    );
    assert_eq!(hits.rect(1), Some(Rect::new(3, 0, 5, 1)));
    let dot = line.spans.iter().find(|span| span.content == "●").unwrap();
    assert_eq!(dot.style.bg, Some(Color::Yellow));
    // Fewer marks than tabs is fine.
    let (line, _) = tab_line(
        &titles(&["a", "b", "c"]),
        &marks[..1],
        0,
        Rect::new(0, 0, 20, 1),
    );
    assert_eq!(text(&line), " a  b  c ");
}

#[test]
fn wide_characters_take_two_columns_in_a_tab_row() {
    let names = titles(&["日本", "x"]);
    let (line, hits) = tab_line(&names, &[], 0, Rect::new(0, 0, 20, 1));
    assert_eq!(text(&line), " 日本  x ");
    assert_eq!(hits.rect(0), Some(Rect::new(0, 0, 6, 1)));
    assert_eq!(hits.rect(1), Some(Rect::new(6, 0, 3, 1)));
}

#[test]
fn an_action_row_that_fits_shows_each_key_then_its_name() {
    let (line, hits) = action_row(&["n new", "d delete"], Rect::new(3, 1, 30, 1));
    assert_eq!(text(&line), "n new  d delete");
    assert_eq!(
        hits.0,
        [(0, Rect::new(3, 1, 5, 1)), (1, Rect::new(10, 1, 8, 1))]
    );
    let key = &line.spans[0];
    assert_eq!(key.content, "n");
    assert!(
        key.style.add_modifier.contains(Modifier::BOLD),
        "keys stand out"
    );
    assert_eq!(line.spans[1].style.fg, Some(Color::Gray));
    // Exactly as wide as the row still fits.
    let (line, hits) = action_row(&["n new", "d delete"], Rect::new(0, 0, 15, 1));
    assert_eq!((text(&line).as_str(), hits.0.len()), ("n new  d delete", 2));
}

#[test]
fn an_action_row_too_narrow_ends_in_dots_that_stand_for_the_rest() {
    let actions = ["n new", "d del", "r rename"];
    let (line, hits) = action_row(&actions, Rect::new(10, 2, 15, 1));
    assert_eq!(
        text(&line),
        "n new  d del  …",
        "the dots fill the row exactly"
    );
    assert_eq!(hits.0.len(), 3);
    assert_eq!(
        hits.0[2],
        (3, Rect::new(23, 2, 2, 1)),
        "the space before … takes clicks too"
    );
    assert_eq!(hits.at(24, 2), Some(actions.len()));

    let (line, hits) = action_row(&["n new"], Rect::new(0, 0, 3, 1));
    assert_eq!(text(&line), "…", "none fit, only the dots");
    assert_eq!(hits.0, [(1, Rect::new(0, 0, 1, 1))]);

    let (line, hits) = action_row(&[], Rect::new(0, 0, 10, 1));
    assert_eq!((text(&line), hits.0.len()), (String::new(), 0));
}
