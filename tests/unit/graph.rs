//! Unit tests for `src/repo/graph.rs`. Compiled as its `tests` module through the `#[path]` there, so
//! they reach private items.

use super::*;

fn commit(hash: &str, parents: &[&str]) -> Commit {
    Commit {
        hash: hash.to_owned(),
        parents: parents.iter().map(|p| p.to_string()).collect(),
        ..Commit::default()
    }
}

fn text(commits: &[Commit]) -> Vec<String> {
    rows(commits, usize::MAX)
        .iter()
        .map(|row| {
            let line: String = row.iter().map(|span| span.content.as_ref()).collect();
            line.trim_end().to_owned()
        })
        .collect()
}

#[test]
fn branches_fork_merge_and_cross() {
    let merge = [
        commit("m", &["a", "s"]),
        commit("s", &["a"]),
        commit("a", &["r"]),
        commit("r", &[]),
    ];
    assert_eq!(text(&merge), ["●─╮", "│ ●", "●─╯", "●"]);

    // Two tips, then a merge whose second line crosses the other branch.
    let crossing = [
        commit("t1", &["p"]),
        commit("t2", &["q"]),
        commit("p", &["z", "w"]),
        commit("q", &["z"]),
        commit("w", &["z"]),
        commit("z", &[]),
    ];
    assert_eq!(
        text(&crossing),
        ["●", "│ ●", "●─┼─╮", "│ ● │", "│ │ ●", "●─┴─╯"]
    );

    // A second parent that another lane already waits for joins it.
    let joining = [
        commit("x", &["b"]),
        commit("y", &["c", "b"]),
        commit("c", &["b"]),
        commit("b", &[]),
    ];
    assert_eq!(text(&joining), ["●", "├─●", "│ ●", "●─╯"]);

    let mut head = commit("h", &[]);
    head.refs = vec![Ref::Head(Some("main".to_owned()))];
    assert_eq!(text(&[head]), ["◉"]);

    let cut: Vec<String> = (rows(&crossing, 4).iter())
        .map(|row| row.iter().map(|span| span.content.as_ref()).collect())
        .collect();
    assert_eq!(cut, ["● ", "│ ● ", "●─… ", "│ … ", "│ … ", "●─… "]);
}

#[test]
fn lanes_free_up_and_get_reused() {
    let commits = [
        commit("a", &["b", "c"]),
        commit("c", &["d"]),
        commit("b", &["d"]),
        commit("d", &[]),
        commit("e", &[]),
    ];
    let rows = text(&commits);
    assert_eq!(rows, ["●─╮", "│ ●", "● │", "●─╯", "●"]);
}

/// Each span's text and color.
fn colored(row: &[Span<'static>]) -> Vec<(String, Color)> {
    (row.iter())
        .map(|span| (span.content.to_string(), span.style.fg.unwrap()))
        .collect()
}

/// Eight branch tips whose parents aren't on the page, as when history is cut off.
fn tips(count: usize) -> Vec<Commit> {
    (0..count)
        .map(|i| commit(&format!("t{i}"), &[&format!("p{i}")]))
        .collect()
}

#[test]
fn an_octopus_merge_fans_out_to_every_parent() {
    let octopus = [
        commit("m", &["a", "b", "c"]),
        commit("c", &["r"]),
        commit("b", &["r"]),
        commit("a", &["r"]),
        commit("r", &[]),
    ];
    assert_eq!(
        text(&octopus),
        ["●─┬─╮", "│ │ ●", "│ ● │", "● │ │", "●─┴─╯"]
    );
}

#[test]
fn each_lane_keeps_its_color_and_colors_repeat_after_six() {
    let rows = rows(&tips(8), usize::MAX);
    let texts: Vec<String> = (rows.iter())
        .map(|row| {
            row.iter()
                .map(|span| span.content.as_ref())
                .collect::<String>()
        })
        .map(|line| line.trim_end().to_owned())
        .collect();
    assert_eq!(texts[0], "●");
    assert_eq!(
        texts[7], "│ │ │ │ │ │ │ ●",
        "a tip whose parent is missing keeps its lane"
    );
    use Color::{Blue, Cyan, Green, Magenta, Red, Yellow};
    let last: Vec<(String, Color)> = [Blue, Green, Yellow, Magenta, Cyan, Red, Blue]
        .into_iter()
        .map(|color| ("│ ".to_owned(), color))
        .chain([("● ".to_owned(), Green)])
        .collect();
    assert_eq!(colored(&rows[7]), last);
    let dot = &rows[6][6];
    assert_eq!(
        (dot.content.as_ref(), dot.style.fg),
        ("● ", Some(Blue)),
        "the seventh lane is blue again"
    );
    assert!(dot.style.add_modifier.contains(Modifier::BOLD));
    assert!(
        !rows[7][0].style.add_modifier.contains(Modifier::BOLD),
        "lines aren't bold"
    );
}

#[test]
fn the_line_to_a_merged_lane_takes_the_farthest_lanes_color() {
    use Color::{Blue, Green};
    let merge = [
        commit("m", &["a", "s"]),
        commit("s", &["a"]),
        commit("a", &[]),
    ];
    let rows = rows(&merge, usize::MAX);
    let row = |text: &str, color| (text.to_owned(), color);
    assert_eq!(colored(&rows[0]), [row("●", Blue), row("─╮ ", Green)]);
    assert_eq!(colored(&rows[2]), [row("●", Blue), row("─╯ ", Green)]);

    // A line going left takes the color of the lane it reaches.
    let joining = [
        commit("x", &["b"]),
        commit("y", &["c", "b"]),
        commit("c", &["b"]),
        commit("b", &[]),
    ];
    let rows = super::rows(&joining, usize::MAX);
    assert_eq!(colored(&rows[1]), [row("├─", Blue), row("● ", Green)]);
}

#[test]
fn rows_wider_than_the_space_are_cut_and_end_in_an_ellipsis() {
    let commits = tips(8);
    let line = |max: usize, index: usize| -> String {
        rows(&commits, max)[index]
            .iter()
            .map(|span| span.content.as_ref())
            .collect()
    };
    assert_eq!(line(16, 7), "│ │ │ │ │ │ │ ● ", "exactly as wide fits");
    assert_eq!(line(15, 7), "│ │ │ │ │ │ │… ");
    assert_eq!(line(6, 7), "│ │ … ");
    assert_eq!(line(2, 7), "… ");
    assert_eq!(line(2, 0), "● ", "a narrow row is left alone");
    for max in 2..20 {
        for row in rows(&commits, max) {
            let width: usize = row.iter().map(|span| span.content.chars().count()).sum();
            assert!(width <= max, "{width} columns in {max}");
        }
    }
    let cut = rows(&commits, 6);
    let ellipsis = cut[7]
        .iter()
        .find(|span| span.content.contains('…'))
        .unwrap();
    assert_eq!(ellipsis.style.fg, Some(Color::DarkGray));
}

#[test]
fn head_is_drawn_apart_on_a_branch_or_detached() {
    let mut detached = commit("h", &[]);
    detached.refs = vec![Ref::Head(None)];
    assert_eq!(text(&[detached]), ["◉"]);
    let mut named = commit("n", &[]);
    named.refs = vec![Ref::Branch("main".into()), Ref::Tag("v1".into())];
    assert_eq!(text(&[named]), ["●"], "other names don't make it HEAD");
    assert!(rows(&[], 10).is_empty(), "no commits, no rows");
}

#[test]
fn a_lane_freed_in_the_middle_is_taken_by_the_next_branch() {
    let commits = [
        commit("t1", &["p1"]),
        commit("t2", &["p2"]),
        commit("t3", &["p3"]),
        commit("p2", &[]),
        commit("t4", &["p4"]),
    ];
    assert_eq!(
        text(&commits),
        ["●", "│ ●", "│ │ ●", "│ ● │", "│ ● │"],
        "t4 goes where p2's branch ended, not to a fourth lane"
    );
    let rows = rows(&commits, usize::MAX);
    assert_eq!(
        rows[4][1].style.fg,
        Some(Color::Green),
        "the lane's own color"
    );
}
