//! Unit tests for `src/panes/markdown.rs`.

use super::*;

/// The lines alone.
fn render(text: &str, width: u16) -> Vec<Line<'static>> {
    super::render(text, width).0
}

fn text(lines: &[Line]) -> Vec<String> {
    (lines.iter())
        .map(|line| {
            line.spans
                .iter()
                .map(|s| s.content.as_ref())
                .collect::<String>()
        })
        .map(|line| line.trim_end().to_owned())
        .collect()
}

#[test]
fn headings_lose_their_hashes_and_the_top_two_get_a_rule() {
    let lines = text(&render("# Title\n\nBody\n\n### Small\n", 20));
    assert_eq!(lines, ["Title", &"─".repeat(20), "", "Body", "", "Small"]);
}

#[test]
fn list_items_wrap_under_their_text_and_tasks_show_a_box() {
    let lines = text(&render(
        "- one two three four\n  - nested\n- [x] done\n",
        12,
    ));
    assert_eq!(lines, ["• one two", "  three four", "  • nested", "☑ done"]);
    assert_eq!(
        text(&render("3. three\n4. four\n", 20)),
        ["3. three", "4. four"]
    );
}

#[test]
fn table_columns_line_up_and_keep_their_alignment() {
    let lines = text(&render(
        "| Name | N |\n|---|--:|\n| a | 10 |\n| bbb | 2 |\n",
        40,
    ));
    assert_eq!(
        lines,
        [" Name │  N", "──────┼────", " a    │ 10", " bbb  │  2"]
    );
}

#[test]
fn code_blocks_are_highlighted_and_never_wrapped() {
    let long = "x".repeat(50);
    let lines = render(
        &format!("```rust\nfn main() {{ let {long} = 1; }}\n```\n"),
        20,
    );
    assert_eq!(lines.len(), 1);
    assert!(text(&lines)[0].starts_with("│ fn main()"));
    let colors: std::collections::HashSet<_> = lines[0].spans.iter().map(|s| s.style.fg).collect();
    assert!(colors.len() > 2, "highlighted: {colors:?}");
}

#[test]
fn quotes_get_a_bar_and_alerts_their_label() {
    assert_eq!(text(&render("> said\n", 20)), ["▎ said"]);
    assert_eq!(
        text(&render("> [!WARNING]\n> Hot\n", 20)),
        ["▎ ⚠ Warning", "▎ Hot"]
    );
}

#[test]
fn html_shows_its_text_and_images_their_alt() {
    let lines = text(&render(
        "<div align=\"center\">\n\n<img src=\"a.svg\" alt=\"Logo\">\n\n</div>\n\nHi <b>there</b>\n",
        30,
    ));
    assert_eq!(lines, ["▣ Logo", "", "Hi there"]);
}

#[test]
fn a_word_longer_than_a_line_is_split() {
    assert_eq!(
        text(&render(&"a".repeat(15), 10)),
        ["a".repeat(10), "a".repeat(5)]
    );
}

#[test]
fn pictures_from_the_project_get_lines_of_their_own_and_web_images_stay_text() {
    let (lines, images) = super::render(
        "Hi ![Shot](docs/a.png?raw=1) there\n\n<a href=\"x\"><img src=\"logo.svg\" width=\"72\" alt=\"Logo\"></a>\n\n[![CI](https://x/b.svg)](https://x) <img src=\"/abs.png\" alt=\"Abs\">\n",
        30,
    );
    assert_eq!(
        text(&lines),
        ["Hi", "▣ Shot", "there", "", "▣ Logo", "", "▣ CI ▣ Abs"]
    );
    let image = |lines, src: &str, width| Image {
        lines,
        src: src.to_owned(),
        width,
    };
    assert_eq!(
        images,
        [
            image(1..2, "docs/a.png?raw=1", None),
            image(4..5, "logo.svg", Some(72)),
        ]
    );
}

/// Each row's text, and the style of each piece of it.
fn pieces(rows: &[Vec<Span<'static>>]) -> Vec<Vec<(String, Style)>> {
    (rows.iter())
        .map(|row| {
            row.iter()
                .map(|s| (s.content.to_string(), s.style))
                .collect()
        })
        .collect()
}

fn piece(text: &str, style: Style) -> (String, Style) {
    (text.to_owned(), style)
}

fn wrapped(text: &str, room: usize) -> Vec<String> {
    (wrap(&[Span::raw(text.to_owned())], room).iter())
        .map(|row| row.iter().map(|s| s.content.as_ref()).collect())
        .collect()
}

#[test]
fn only_relative_paths_count_as_pictures_from_the_project() {
    for src in ["a.png", "docs/shot.png", "../up.png", "a.png?raw=1"] {
        assert!(local(src), "{src} is in the project");
    }
    for src in [
        "",
        "https://x/a.png",
        "data:image/png;base64,AA",
        "/abs.png",
        "#anchor",
        "C:\\a.png",
    ] {
        assert!(!local(src), "{src:?} isn't in the project");
    }
}

#[test]
fn a_gap_is_a_line_of_nothing_but_spaces_and_quote_bars() {
    assert!(is_gap(&Line::default()));
    assert!(is_gap(&Line::from(vec![Span::raw("▎ "), Span::raw("   ")])));
    assert!(!is_gap(&Line::from(vec![Span::raw("▎ "), Span::raw("x")])));
    assert!(!is_gap(&Line::from("─")), "a rule is something");
}

#[test]
fn wrapping_counts_wide_characters_as_two_columns() {
    assert_eq!(wrapped("日本語 日本語", 6), ["日本語 ", "日本語"]);
    assert_eq!(
        wrapped("日本語日本語", 4),
        ["日本", "語日", "本語"],
        "cut between characters, never inside one"
    );
    assert_eq!(
        wrapped("日本語", 5),
        ["日本", "語"],
        "a wide character that doesn't fit the last column goes on the next line"
    );
    assert_eq!(
        wrapped("a  b", 1),
        ["a ", "b"],
        "a space where a line breaks is dropped"
    );
}

#[test]
fn wrapping_keeps_the_style_of_each_word_across_lines() {
    let bold = Style::new().add_modifier(Modifier::BOLD);
    let rows = wrap(
        &[
            Span::raw("aaa "),
            Span::styled("bbb ccc", bold),
            Span::raw(" dd"),
        ],
        7,
    );
    let plain = Style::new();
    assert_eq!(
        pieces(&rows),
        [
            vec![piece("aaa ", plain), piece("bbb ", bold)],
            vec![piece("ccc", bold), piece(" ", plain), piece("dd", plain)],
        ]
    );
    let lines = render("aaa **bbb ccc** dd", 10);
    assert_eq!(text(&lines), ["aaa bbb", "ccc dd"]);
    assert_eq!(lines[1].spans[0].style, bold, "still bold on the next line");
}

#[test]
fn inline_styles_become_modifiers_and_code_gets_a_ground() {
    let lines = render("*it* **bold** ~~gone~~ [link](https://x) `code`", 80);
    assert_eq!(text(&lines), ["it bold gone link  code"]);
    let style_of = |word: &str| {
        (lines[0].spans.iter())
            .find(|span| span.content.trim() == word)
            .unwrap_or_else(|| panic!("no {word}"))
            .style
    };
    let with = |modifier| Style::new().add_modifier(modifier);
    assert_eq!(style_of("it"), with(Modifier::ITALIC));
    assert_eq!(style_of("bold"), with(Modifier::BOLD));
    assert_eq!(style_of("gone"), with(Modifier::CROSSED_OUT));
    assert_eq!(
        style_of("link"),
        with(Modifier::UNDERLINED).fg(Color::LightBlue),
        "a link shows its text, not where it goes"
    );
    assert_eq!(style_of("code"), Style::new().bg(Color::DarkGray));
}

#[test]
fn the_top_three_heading_levels_are_colored_and_the_rest_only_bold() {
    let lines = render("# One\n\n## Two\n\n### Three\n\n#### Four\n", 10);
    let rule = "─".repeat(10);
    assert_eq!(
        text(&lines),
        ["One", &rule, "", "Two", &rule, "", "Three", "", "Four"]
    );
    for index in [0, 3, 6] {
        let style = lines[index].spans[0].style;
        assert!(
            style.add_modifier.contains(Modifier::BOLD) && style.fg.is_some(),
            "{index}: {style:?}"
        );
    }
    assert_eq!(
        lines[8].spans[0].style,
        Style::new().add_modifier(Modifier::BOLD),
        "level four isn't colored"
    );
}

#[test]
fn a_rule_spans_the_width_with_space_around_it() {
    assert_eq!(
        text(&render("above\n\n---\n\nbelow\n", 12)),
        ["above", "", &"─".repeat(12), "", "below"]
    );
    assert_eq!(render("---", 12)[0].style.fg, Some(theme::MUTED));
}

#[test]
fn a_soft_break_joins_lines_and_a_hard_break_splits_them() {
    assert_eq!(text(&render("one\ntwo\n", 20)), ["one two"]);
    assert_eq!(
        text(&render("one  \ntwo\\\nthree\n", 20)),
        ["one", "two", "three"]
    );
}

#[test]
fn nested_quotes_draw_a_bar_for_each_level() {
    assert_eq!(
        text(&render("> outer\n>\n> > inner\n", 20)),
        ["▎ outer", "▎", "▎ ▎ inner"]
    );
    let plain = render("> x\n", 20);
    assert_eq!(
        plain[0].spans[0].style.fg,
        Some(theme::MUTED),
        "a plain quote's bar is muted"
    );
}

#[test]
fn each_alert_kind_has_its_label_and_color() {
    for (kind, label, color) in [
        ("NOTE", "ⓘ Note", Color::LightBlue),
        ("TIP", "✓ Tip", Color::LightGreen),
        ("IMPORTANT", "❢ Important", Color::LightMagenta),
        ("WARNING", "⚠ Warning", Color::Yellow),
        ("CAUTION", "⚠ Caution", Color::LightRed),
    ] {
        let lines = render(&format!("> [!{kind}]\n> Text\n"), 30);
        assert_eq!(
            text(&lines),
            [format!("▎ {label}"), "▎ Text".to_owned()],
            "{kind}"
        );
        assert_eq!(lines[0].spans[0].style.fg, Some(color), "{kind}'s bar");
        assert_eq!(
            lines[0].spans[1].style,
            Style::new().fg(color).add_modifier(Modifier::BOLD),
            "{kind}'s label"
        );
    }
}

#[test]
fn numbered_items_line_up_under_markers_of_any_width() {
    assert_eq!(
        text(&render("9. nine is long\n10. ten\n", 10)),
        ["9. nine is", "   long", "10. ten"]
    );
}

#[test]
fn an_unchecked_task_shows_an_empty_box() {
    assert_eq!(
        text(&render("- [ ] todo\n- [x] done\n", 20)),
        ["☐ todo", "☑ done"]
    );
}

#[test]
fn a_list_has_space_around_it_but_a_nested_one_does_not() {
    assert_eq!(
        text(&render("Para\n- a\n  - b\n- c\n\nAfter\n", 20)),
        ["Para", "", "• a", "  • b", "• c", "", "After"]
    );
}

#[test]
fn an_indented_code_block_is_drawn_as_it_is_with_tabs_as_spaces() {
    assert_eq!(
        text(&render("text\n\n    a\tb\n    c\n", 20)),
        ["text", "", "│ a    b", "│ c"]
    );
}

#[test]
fn a_code_block_in_a_list_item_is_indented_with_it() {
    assert_eq!(
        text(&render("- item\n\n  ```\n  code\n  ```\n", 20)),
        ["• item", "", "  │ code"]
    );
}

#[test]
fn an_empty_code_block_takes_no_lines() {
    assert_eq!(text(&render("a\n\n```\n```\n\nb\n", 20)), ["a", "", "b"]);
}

#[test]
fn a_centered_column_splits_its_room_and_a_short_row_is_filled_out() {
    assert_eq!(
        text(&render("| a | b |\n|:-:|---|\n| long | x |\n| y |\n", 40)),
        ["  a   │ b", "──────┼───", " long │ x", "  y   │"]
    );
}

#[test]
fn a_table_in_a_quote_keeps_the_bar() {
    assert_eq!(
        text(&render("> | a |\n> |---|\n> | b |\n", 20)),
        ["▎  a", "▎ ───", "▎  b"]
    );
}

#[test]
fn a_picture_in_a_table_stays_text() {
    let (lines, images) = super::render("| ![pic](a.png) |\n|---|\n| x |\n", 20);
    assert_eq!(text(&lines), [" ▣ pic", "───────", " x"]);
    assert!(images.is_empty(), "a table has no room for a picture");
}

#[test]
fn nothing_renders_as_no_lines_and_trailing_space_is_dropped() {
    assert!(render("", 20).is_empty());
    assert!(render("\n\n\n", 20).is_empty());
    assert_eq!(text(&render("a\n\n\n\n", 20)), ["a"]);
}

#[test]
fn a_page_narrower_than_ten_columns_is_laid_out_ten_wide() {
    assert_eq!(
        text(&render(&"a".repeat(15), 3)),
        ["a".repeat(10), "a".repeat(5)]
    );
    assert_eq!(text(&render("---", 0)), ["─".repeat(10)]);
}

#[test]
fn html_comments_vanish_and_tags_leave_their_text() {
    assert!(render("<!-- hidden -->\n", 20).is_empty());
    assert_eq!(text(&render("<p>Hi</p>\n", 20)), ["Hi"]);
    assert_eq!(text(&render("a <kbd>Ctrl</kbd> b\n", 20)), ["a Ctrl b"]);
}

#[test]
fn an_html_picture_reads_its_attributes_in_any_case() {
    let (lines, images) = super::render("<IMG SRC=\"a.png\" ALT=\"Shot\" WIDTH=\"wide\">\n", 30);
    assert_eq!(text(&lines), ["▣ Shot"]);
    assert_eq!(
        images,
        [Image {
            lines: 0..1,
            src: "a.png".into(),
            width: None
        }],
        "a width that isn't a number is left out"
    );
    let alt = lines[0].spans[0].style;
    assert_eq!(alt, muted().add_modifier(Modifier::ITALIC));
}
