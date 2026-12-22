//! Unit tests for `src/agents/assist.rs`. Compiled as its `tests` module through the `#[path]` there, so
//! they reach private items.

use super::*;

fn lines(text: &str) -> Vec<String> {
    text.split('\n').map(str::to_owned).collect()
}

#[test]
fn stream_lines_give_text_then_the_answer() {
    let delta = r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hel"}}}"#;
    assert_eq!(parse_stream_line(delta), Some(Piece::Text("Hel".into())));
    let thinking = r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"thinking_delta","thinking":"hm"}}}"#;
    assert_eq!(parse_stream_line(thinking), None);
    let done = r#"{"type":"result","subtype":"success","is_error":false,"result":"Hello"}"#;
    assert_eq!(
        parse_stream_line(done),
        Some(Piece::Done(Ok("Hello".into())))
    );
    let failed = r#"{"type":"result","is_error":true,"result":"Not logged in"}"#;
    assert_eq!(
        parse_stream_line(failed),
        Some(Piece::Done(Err("Claude failed: Not logged in".into())))
    );
    assert_eq!(
        parse_stream_line(r#"{"type":"system","subtype":"init"}"#),
        None
    );
    assert_eq!(parse_stream_line("not json"), None);
}

#[test]
fn prompts_carry_the_selection_the_thread_and_the_cursor() {
    let text = lines("fn main() {\n    let x = 1;\n    println!(\"{x}\");\n}");
    let place = Place {
        path: "src/main.rs",
        language: "Rust",
        lines: &text,
        start: Pos { line: 1, col: 4 },
        end: Pos { line: 1, col: 14 },
    };
    let turns = [Turn {
        question: "what is x?".into(),
        answer: "One.".into(),
        failed: false,
    }];
    let ask = ask_prompt(&place, &turns, "why?");
    assert!(ask.contains("`src/main.rs` (Rust) open:"));
    assert!(ask.contains("selected lines 2-2:\n```\nlet x = 1;\n```"));
    assert!(ask.contains("Earlier they asked: what is x?\nYou answered: One."));
    assert!(ask.ends_with("Question: why?\n"));
    assert!(!ask.contains(CURSOR));

    let insert = Place {
        start: Pos { line: 2, col: 4 },
        end: Pos { line: 2, col: 4 },
        ..place
    };
    let edit = edit_prompt(&insert, &[], "log it");
    assert!(edit.contains(&format!("    {CURSOR}println!")));
    assert!(edit.contains("to insert at"));
}

#[test]
fn a_long_file_is_cut_to_the_lines_around_the_cursor() {
    let text: Vec<String> = (0..20_000).map(|n| format!("line {n}")).collect();
    let place = Place {
        path: "big.txt",
        language: "Plain Text",
        lines: &text,
        start: Pos {
            line: 10_000,
            col: 0,
        },
        end: Pos {
            line: 10_000,
            col: 0,
        },
    };
    let excerpt = place.excerpt(true);
    assert!(excerpt.len() < MAX_FILE + 200);
    assert!(excerpt.contains(&format!("{CURSOR}line 10000\n")));
    assert!(excerpt.contains("line 9000\n") && excerpt.contains("line 11000\n"));
    assert!(!excerpt.contains("line 1\n"));
    assert!(excerpt.contains(", lines "));
}

#[test]
fn suggestions_see_what_is_around_the_cursor() {
    let text = lines("a\nbc\nde");
    let (before, after) = around(&text, Pos { line: 1, col: 1 });
    assert_eq!((before.as_str(), after.as_str()), ("a\nb", "c\nde"));
    let prompt = complete_prompt("x.rs", "Rust", &text, Pos { line: 1, col: 1 });
    assert!(prompt.contains(&format!("a\nb{CURSOR}c\nde")));
}

#[test]
fn edits_lose_fences_and_keep_the_selection_s_line_break() {
    assert_eq!(unfence("```rust\nlet y = 2;\n```"), "let y = 2;");
    assert_eq!(unfence("```\na\nb\n```\n"), "a\nb");
    assert_eq!(unfence("let y = 2;"), "let y = 2;");
    let line = |line| Pos { line, col: 0 };
    assert_eq!(fit(line(1), line(2), "let y = 2;".into()), "let y = 2;\n");
    assert_eq!(fit(line(1), line(2), "let y = 2;\n".into()), "let y = 2;\n");
    let end = Pos { line: 1, col: 3 };
    assert_eq!(fit(line(1), end, "y".into()), "y");
}

#[test]
fn tab_switches_mode_only_where_edits_are_allowed() {
    let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
    let mut ask = Ask::new(0, 0, (Pos::default(), Pos::default()), "a.rs:1".into());
    ask.on_key(key(KeyCode::Tab), "");
    assert_eq!(ask.mode, Mode::Edit);
    ask.editable = false;
    ask.mode = Mode::Ask;
    ask.on_key(key(KeyCode::Tab), "");
    assert_eq!(ask.mode, Mode::Ask);
    assert_eq!(ask.input.text(), "", "and it types nothing");
    ask.on_key(key(KeyCode::Char('h')), "");
    ask.on_key(key(KeyCode::Char('i')), "");
    assert!(matches!(ask.on_key(key(KeyCode::Enter), ""), AskCmd::Send));
    assert_eq!(ask.take_question(), "hi");
    assert_eq!(ask.input.text(), "");
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn turn(question: &str, answer: &str, failed: bool) -> Turn {
    Turn {
        question: question.into(),
        answer: answer.into(),
        failed,
    }
}

fn ask() -> Ask {
    Ask::new(0, 0, (Pos::default(), Pos::default()), "a.rs:3".into())
}

/// A place in `lines` of `a.rs`, from `start` to `end` as (line, col).
fn place(lines: &[String], start: (usize, usize), end: (usize, usize)) -> Place<'_> {
    let pos = |(line, col)| Pos { line, col };
    Place {
        path: "a.rs",
        language: "Rust",
        lines,
        start: pos(start),
        end: pos(end),
    }
}

/// The text of a drawn line.
fn text(line: &Line) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

#[test]
fn a_request_from_a_shortcut_starts_in_edit_mode_ready_to_add_to() {
    let mut ask = ask().with_request("fix it");
    assert_eq!(ask.mode, Mode::Edit);
    assert_eq!(ask.input.text(), "fix it");
    assert_eq!(
        ask.input.cursor,
        Pos { line: 0, col: 6 },
        "after the request"
    );
    ask.on_key(key(KeyCode::Char('!')), "");
    assert_eq!(ask.input.text(), "fix it!");
}

#[test]
fn keys_close_hand_off_send_and_scroll_the_thread() {
    let mut ask = ask();
    assert!(matches!(ask.on_key(key(KeyCode::Esc), ""), AskCmd::Close));
    let alt = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::ALT);
    assert!(matches!(ask.on_key(alt('k'), ""), AskCmd::Handoff));
    assert!(matches!(ask.on_key(alt('j'), ""), AskCmd::None));
    assert!(matches!(
        ask.on_key(key(KeyCode::Char('k')), ""),
        AskCmd::None
    ));
    assert_eq!(
        ask.input.text(),
        "k",
        "a plain k types, other Alt keys don't"
    );
    assert!(matches!(ask.on_key(key(KeyCode::Enter), ""), AskCmd::Send));
    assert_eq!(
        ask.input.text(),
        "k",
        "Enter sends rather than breaking the line"
    );
    ask.on_key(key(KeyCode::BackTab), "");
    assert_eq!(ask.mode, Mode::Edit, "Shift+Tab switches too");
    ask.on_key(key(KeyCode::BackTab), "");
    assert_eq!(ask.mode, Mode::Ask);

    let mut scrolled = |code, rows| {
        ask.on_key(key(code), "");
        assert_eq!(ask.scroll, rows, "after {code:?}");
    };
    scrolled(KeyCode::Up, 1);
    scrolled(KeyCode::Up, 2);
    scrolled(KeyCode::PageUp, 10);
    scrolled(KeyCode::Down, 9);
    scrolled(KeyCode::PageDown, 1);
    scrolled(KeyCode::PageDown, 0);
    scrolled(KeyCode::Down, 0);
}

#[test]
fn a_pasted_text_becomes_one_line_and_a_sent_question_is_trimmed() {
    let mut ask = ask();
    let paste = KeyEvent::new(KeyCode::Char('v'), KeyModifiers::CONTROL);
    ask.on_key(paste, "a\nb\r\nc");
    assert_eq!(ask.input.text(), "a b  c", "each line break is a space");
    ask.input = Buffer::from_text("  why?  ");
    ask.scroll = 5;
    assert_eq!(ask.take_question(), "why?");
    assert_eq!(ask.input.text(), "", "the question leaves the input");
    assert_eq!(ask.scroll, 0, "and the thread shows its end");
}

#[test]
fn the_transcript_and_the_thread_so_far_leave_out_failed_turns() {
    let mut ask = ask();
    assert_eq!(ask.transcript(), "");
    assert_eq!(earlier(&[]), "");
    ask.turns = vec![
        turn("a", "b\n", false),
        turn("x", "Claude failed", true),
        turn("c", "  d  ", false),
        turn("e", "", false),
    ];
    assert_eq!(
        ask.transcript(),
        "Q: a\nA: b\n\nQ: c\nA: d\n\nQ: e\nA: \n\n",
        "answers are trimmed"
    );
    assert_eq!(
        earlier(&ask.turns),
        "\nEarlier they asked: a\nYou answered: b\n\nEarlier they asked: c\nYou answered: d\n",
        "nor one still unanswered"
    );
}

#[test]
fn a_selection_is_its_text_across_lines() {
    let text = lines("zero\none\ntwo");
    assert_eq!(
        place(&text, (1, 0), (1, 3)).selected().as_deref(),
        Some("one")
    );
    assert_eq!(
        place(&text, (0, 2), (2, 1)).selected().as_deref(),
        Some("ro\none\nt")
    );
    assert_eq!(
        place(&text, (0, 1), (1, 0)).selected().as_deref(),
        Some("ero\n"),
        "up to the start of the next line"
    );
    assert_eq!(
        place(&text, (1, 2), (1, 2)).selected(),
        None,
        "just a cursor"
    );
}

#[test]
fn the_context_says_where_the_cursor_or_selection_is() {
    let text = lines("fn a() {}");
    let file = "The user has `a.rs` (Rust) open:\n```\nfn a() {}\n```\n";
    let cursor = place(&text, (0, 3), (0, 3));
    assert_eq!(
        cursor.context(false),
        format!("{file}\nThe cursor is on line 1.\n")
    );
    assert_eq!(
        cursor.context(true),
        format!(
            "The user has `a.rs` (Rust) open:\n```\nfn {CURSOR}a() {{}}\n```\n\n{CURSOR} marks the cursor.\n"
        )
    );
    assert_eq!(
        place(&text, (0, 0), (0, 2)).context(false),
        format!("{file}\nThey selected lines 1-1:\n```\nfn\n```\n")
    );
}

#[test]
fn an_edit_of_a_selection_rewrites_it_without_a_cursor_mark() {
    let text = lines("let a = 1;\nlet b = 2;\nlet c = 3;");
    let selection = place(&text, (0, 0), (1, 10));
    let turns = [turn("make it const", "Done.", false)];
    let prompt = edit_prompt(&selection, &turns, "rename b");
    assert!(prompt.contains("Rewrite the selected text"), "{prompt}");
    assert!(prompt.contains("They selected lines 1-2:\n```\nlet a = 1;\nlet b = 2;\n```"));
    assert!(prompt.contains("Earlier they asked: make it const\nYou answered: Done."));
    assert!(
        !prompt.contains(CURSOR),
        "a selection has no cursor to mark"
    );
    assert!(prompt.ends_with("Request: rename b\n"));
    let question = ask_prompt(&place(&text, (2, 0), (2, 0)), &[], "what's c?");
    assert!(question.contains("The cursor is on line 3."), "{question}");
    assert!(question.ends_with("Question: what's c?\n"));
}

#[test]
fn a_long_file_is_cut_at_its_ends_too() {
    let text: Vec<String> = (0..20_000).map(|n| format!("line {n}")).collect();
    let top = place(&text, (0, 0), (0, 0)).excerpt(false);
    assert!(
        top.starts_with("The user has `a.rs` (Rust) open, lines 1-"),
        "{}",
        &top[..80]
    );
    assert!(top.contains(" of 20000:\n```\nline 0\nline 1\n"));
    let last = text.len() - 1;
    let bottom = place(&text, (last, 0), (last, 0)).excerpt(false);
    assert!(
        bottom.contains("-20000 of 20000:\n```\n"),
        "{}",
        &bottom[..80]
    );
    assert!(bottom.ends_with("line 19998\nline 19999\n```\n"));
    for excerpt in [&top, &bottom] {
        assert!(excerpt.len() < MAX_FILE + 200, "{}", excerpt.len());
    }

    let huge = vec!["a".to_owned(), "x".repeat(70_000), "b".to_owned()];
    assert_eq!(
        place(&huge, (1, 0), (1, 0)).excerpt(false),
        format!(
            "The user has `a.rs` (Rust) open, lines 2-2 of 3:\n```\n{}\n```\n",
            "x".repeat(70_000)
        ),
        "a line longer than the limit is still shown, alone"
    );
}

#[test]
fn suggestions_see_only_so_much_before_and_after_the_cursor() {
    let text: Vec<String> = (0..100)
        .map(|n| format!("{n:02}{}", "x".repeat(97)))
        .collect();
    let (before, _) = around(&text, Pos { line: 99, col: 0 });
    assert_eq!(
        before,
        text[59..99].join("\n") + "\n",
        "whole lines until there are {BEFORE} characters"
    );
    let (_, after) = around(&text, Pos { line: 0, col: 0 });
    assert_eq!(
        after,
        text[0..16].join("\n"),
        "whole lines until there are {AFTER} characters"
    );
    let short = lines("ab");
    assert_eq!(
        around(&short, Pos { line: 0, col: 2 }),
        ("ab".to_owned(), String::new()),
        "nothing after the end of the file"
    );
    let prompt = complete_prompt("x.rs", "Rust", &short, Pos { line: 0, col: 2 });
    assert!(prompt.contains("`x.rs` (Rust)"));
    assert!(
        prompt.ends_with(&format!("```\nab{CURSOR}\n```\n")),
        "{prompt}"
    );
}

#[test]
fn stream_lines_of_other_shapes_are_skipped_or_read_as_empty() {
    let delta = |delta: &str| {
        parse_stream_line(&format!(
            r#"{{"type":"stream_event","event":{{"type":"content_block_delta","delta":{delta}}}}}"#
        ))
    };
    assert_eq!(
        delta(r#"{"type":"text_delta","text":""}"#),
        Some(Piece::Text(String::new()))
    );
    assert_eq!(delta(r#"{"type":"text_delta"}"#), None, "no text");
    assert_eq!(
        delta(r#"{"type":"text_delta","text":5}"#),
        None,
        "text that isn't text"
    );
    assert_eq!(
        delta(r#"{"type":"input_json_delta","partial_json":"{"}"#),
        None
    );
    assert_eq!(
        parse_stream_line(r#"{"type":"stream_event","event":{"type":"message_start"}}"#),
        None
    );
    assert_eq!(
        parse_stream_line(r#"{"type":"result","is_error":false}"#),
        Some(Piece::Done(Ok(String::new()))),
        "a result with no text"
    );
    assert_eq!(
        parse_stream_line(r#"{"type":"result","is_error":true}"#),
        Some(Piece::Done(Err("Claude failed: ".into())))
    );
    for odd in [r#"{"type":5}"#, "[]", "", r#"{"result":"x"}"#] {
        assert_eq!(parse_stream_line(odd), None, "{odd:?}");
    }
}

#[test]
fn fences_come_off_only_when_they_wrap_the_whole_answer() {
    assert_eq!(unfence("```rust\na\n```  \n"), "a", "space after the fence");
    assert_eq!(
        unfence("```rust\n\n  a\n\n```"),
        "\n  a\n",
        "indents and blank lines inside stay"
    );
    assert_eq!(unfence("```\n```"), "", "an empty block");
    for kept in ["```rust\nfn x() {}", "code\n```", "  ```\na\n```", "a  \n"] {
        assert_eq!(unfence(kept), kept, "{kept:?} isn't wrapped");
    }
}

#[test]
fn an_edit_keeps_the_line_break_of_a_range_that_ends_a_line() {
    let pos = |line, col| Pos { line, col };
    assert_eq!(fit(pos(1, 4), pos(3, 0), "x".into()), "x\n");
    assert_eq!(fit(pos(0, 2), pos(1, 0), "x".into()), "x\n");
    assert_eq!(
        fit(pos(1, 0), pos(1, 0), "x".into()),
        "x",
        "an insert at a line's start ends no line"
    );
    assert_eq!(fit(pos(1, 0), pos(2, 1), "x".into()), "x");
}

#[test]
fn every_new_request_makes_the_one_before_stale() {
    let first = next_id();
    let second = next_id();
    assert!(second > first, "ids only grow");
    assert!(CURRENT.load(Ordering::Relaxed) >= second);
    cancel();
    assert!(
        CURRENT.load(Ordering::Relaxed) > second,
        "after a cancel, no request under way counts"
    );
}

#[test]
fn in_tests_requests_answer_with_an_error_instead_of_asking_claude() {
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let root = PathBuf::from("/nowhere");
    stream(41, root.clone(), "hi".into(), tx.clone());
    edit(42, root, "hi".into(), tx);
    let mut replies = Vec::new();
    for _ in 0..2 {
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Event::Assist(id, Reply::Done(answer) | Reply::Edit(answer))) => {
                replies.push((id, answer))
            }
            _ => panic!("each request should answer"),
        }
    }
    replies.sort_by_key(|reply| reply.0);
    let refused = || Err("Tests never ask the real Claude".to_owned());
    assert_eq!(replies, [(41, refused()), (42, refused())]);
}

#[test]
fn the_thread_shows_a_hint_then_questions_and_answers_with_code_colored() {
    let mut ask = ask();
    let hint = |ask: &Ask| text(&thread_lines(ask)[0]);
    assert_eq!(hint(&ask), "Ask about this code. Tab switches to Edit.");
    ask.editable = false;
    assert_eq!(hint(&ask), "Ask about this code.");
    ask.mode = Mode::Edit;
    assert_eq!(hint(&ask), "Say how to change it. Tab switches to Ask.");

    ask.turns = vec![
        turn("what?", "Look:\n```rust\n\tlet x = 1;\n```\nDone.", false),
        turn("again", "no network", true),
    ];
    let drawn = thread_lines(&ask);
    let texts: Vec<String> = drawn.iter().map(text).collect();
    assert_eq!(
        texts,
        [
            "› what?",
            "Look:",
            "    let x = 1;",
            "Done.",
            "",
            "› again",
            "no network"
        ],
        "fences are hidden, tabs are spaces, and turns are a line apart"
    );
    assert_eq!(drawn[1].style.fg, None);
    assert_eq!(drawn[2].style.fg, Some(Color::Cyan), "code");
    assert_eq!(drawn[3].style.fg, None, "back to text after the fence");
    assert_eq!(drawn[6].style.fg, Some(theme::FALL), "a failure");
}

#[test]
fn the_popover_shows_its_place_modes_and_what_claude_is_doing() {
    use ratatui::{Terminal, backend::TestBackend};
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    let mut screen = |ask: &mut Ask| {
        terminal
            .draw(|frame| {
                draw(frame, ask, Rect::new(5, 5, 1, 1));
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        (0..30)
            .map(|y| {
                (0..100)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let mut ask = ask();
    ask.editable = false;
    ask.busy = Some((1, Instant::now()));
    ask.input = Buffer::from_text("hello");
    ask.scroll = 1000;
    let shown = screen(&mut ask);
    assert!(shown.contains("Ask Claude · a.rs:3"), "{shown}");
    assert!(shown.contains(" Ask "), "{shown}");
    assert!(
        !shown.contains(" Edit "),
        "no Edit where it can't edit: {shown}"
    );
    assert!(shown.contains("Claude is thinking… "), "{shown}");
    assert!(shown.contains("› hello"), "{shown}");
    assert_eq!(ask.scroll, 0, "nothing to scroll when it all fits");

    ask.editable = true;
    ask.mode = Mode::Edit;
    let shown = screen(&mut ask);
    assert!(shown.contains(" Edit "), "{shown}");
    assert!(shown.contains("Claude is editing… "), "{shown}");
    ask.busy = None;
    assert!(!screen(&mut ask).contains("Claude is"), "idle");
}
