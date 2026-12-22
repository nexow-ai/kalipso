//! Unit tests for `src/ui/welcome.rs`. Compiled as its `tests` module through the `#[path]` there, so
//! they reach private items.

use super::*;

fn temp_dir(name: &str) -> PathBuf {
    crate::test_support::dir(&format!("welcome-{name}"))
}

#[test]
fn links_follow_the_site_pages() {
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs");
    let urls: Vec<&str> = LINKS.iter().map(|(.., url)| *url).collect();
    for entry in fs::read_dir(docs.join("tutorials")).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        let slug = name
            .trim_end_matches(".md")
            .trim_start_matches(|c: char| c.is_ascii_digit());
        let url = format!(
            "https://kalipso.sh/tutorials/{}/",
            slug.trim_start_matches('-')
        );
        assert!(urls.contains(&url.as_str()), "{name} has no link: {url}");
    }
    for url in urls {
        if let Some(page) = url.strip_prefix("https://kalipso.sh/docs/") {
            let name = page.trim_end_matches('/');
            let name = if name.is_empty() { "index" } else { name };
            assert!(
                docs.join(format!("{name}.md")).exists(),
                "{url} has no page"
            );
        }
    }
}

#[test]
fn it_finds_repositories_but_not_hidden_nested_or_deep_ones() {
    let home = temp_dir("repos");
    for repo in [
        "code/app",
        "code/app/vendor/lib",
        ".hidden/x",
        "a/b/c",
        "a/b/c2/d",
        "notes",
    ] {
        fs::create_dir_all(home.join(repo)).unwrap();
    }
    for repo in [
        "code/app",
        "code/app/vendor/lib",
        ".hidden/x",
        "a/b/c",
        "a/b/c2/d",
    ] {
        fs::create_dir_all(home.join(repo).join(".git")).unwrap();
    }
    let mut found = Vec::new();
    find_repos(&home, DEPTH, &mut found);
    found.sort();
    assert_eq!(found, [home.join("a/b/c"), home.join("code/app")]);
}

#[test]
fn typing_filters_projects_or_completes_a_path() {
    let home = temp_dir("candidates");
    for dir in ["code/app", "code/apple", "code/.hidden", "notes"] {
        fs::create_dir_all(home.join(dir)).unwrap();
    }
    fs::write(home.join("code/apricot.txt"), "").unwrap();
    let app = home.join("code/app");
    let projects = vec![(app.clone(), "recent"), (home.join("notes"), "git")];
    let folders = |text: &str| -> Vec<(PathBuf, &str)> { candidates(text, &projects, &home) };

    assert_eq!(folders(""), projects);
    assert_eq!(folders("pp"), [(app.clone(), "recent")]);
    assert_eq!(folders("code app"), [(app.clone(), "recent")]);
    assert_eq!(
        folders("~/code/"),
        [
            (home.join("code"), ""),
            (app.clone(), "recent"),
            (home.join("code/apple"), ""),
        ]
    );
    assert_eq!(
        folders("~/code/ap"),
        [(app.clone(), "recent"), (home.join("code/apple"), "")]
    );
    assert_eq!(folders("~/code/."), [(home.join("code/.hidden"), "")]);
    let absolute = format!("{}/no", home.display());
    assert_eq!(folders(&absolute), [(home.join("notes"), "git")]);
    assert!(folders("~/nothing/").is_empty());
}

#[test]
fn keys_move_past_headings_and_tab_completes_the_folder() {
    let home = temp_dir("keys");
    let mut welcome = Welcome::new(home.clone(), Vec::new(), false);
    assert_eq!(welcome.rows[0], Row::Nothing);
    welcome.step(1);
    assert_eq!(welcome.rows[welcome.list.selected().unwrap()], Row::Shell);
    welcome.step(1);
    assert_eq!(welcome.rows[welcome.list.selected().unwrap()], Row::Link(0));
    welcome.step(-1);
    assert_eq!(welcome.rows[welcome.list.selected().unwrap()], Row::Shell);
    welcome.step(-1);
    assert_eq!(welcome.list.selected(), Some(0));
    welcome.step(100);
    assert_eq!(welcome.list.selected(), Some(welcome.rows.len() - 1));

    // Past the folders that fit, a row says how many more there are, and is passed over.
    let many: Vec<_> = (0..12).map(|n| (home.join(n.to_string()), "git")).collect();
    let mut welcome = Welcome::new(home.clone(), many, false);
    assert_eq!(welcome.rows[FOLDER_ROWS], Row::More(2));
    welcome.step(FOLDER_ROWS as isize - 1);
    welcome.step(1);
    assert_eq!(welcome.rows[welcome.list.selected().unwrap()], Row::Shell);

    fs::create_dir_all(home.join("code/app")).unwrap();
    let mut welcome = Welcome::new(home.clone(), vec![(home.join("code"), "git")], false);
    welcome.complete();
    assert_eq!(welcome.input.text(), "~/code/");
    welcome.step(1);
    welcome.complete();
    assert_eq!(welcome.input.text(), "~/code/app/");
    assert_eq!(
        welcome.open(),
        Break(Some(Choice::Folder(home.join("code/app")))),
        "Enter opens the folder itself"
    );
}

#[test]
fn in_the_window_a_row_and_ctrl_t_open_a_terminal() {
    let home = temp_dir("terminal");
    let projects = vec![(home.join("app"), "recent")];
    let welcome = Welcome::new(home.clone(), projects.clone(), false);
    assert!(
        !welcome.rows.contains(&Row::Terminal),
        "only in the Kalipso window"
    );

    let mut welcome = Welcome::new(home.clone(), projects, true);
    assert_eq!(
        welcome.rows[2],
        Row::Terminal,
        "after the folders and the shell"
    );
    assert_eq!(
        welcome.open(),
        Break(Some(Choice::Folder(home.join("app")))),
        "Enter still opens the first project"
    );
    welcome.step(2);
    assert_eq!(welcome.open(), Break(Some(Choice::Terminal)));
    let ctrl_t = Event::Key(event::KeyEvent::new(
        KeyCode::Char('t'),
        KeyModifiers::CONTROL,
    ));
    welcome.step(-1);
    assert_eq!(welcome.handle(ctrl_t), Break(Some(Choice::Terminal)));
}

/// Types `text` into the welcome a key at a time, `\r` as Enter.
fn type_keys(welcome: &mut Welcome, text: &str) {
    for c in text.chars() {
        let code = match c {
            '\r' => KeyCode::Enter,
            c => KeyCode::Char(c),
        };
        let key = event::KeyEvent::new(code, KeyModifiers::NONE);
        assert_eq!(welcome.handle(Event::Key(key)), Continue(()));
    }
}

/// Feeds the shell what it prints until `done` says so.
fn pump(welcome: &mut Welcome, done: impl Fn(&Welcome) -> bool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while !done(welcome) {
        assert!(
            std::time::Instant::now() < deadline,
            "timed out on the shell"
        );
        welcome.on_output();
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn its_shell_opens_the_folder_it_cds_to() {
    let home = temp_dir("shell");
    let app = home.join("code/app");
    fs::create_dir_all(&app).unwrap();
    let mut welcome = Welcome::new(home.clone(), Vec::new(), false);
    assert_eq!(
        welcome.rows[1],
        Row::Shell,
        "after the folders, in any terminal"
    );
    welcome.step(1);
    assert_eq!(welcome.open(), Continue(()));
    assert!(welcome.popup.is_some(), "{:?}", welcome.message);

    type_keys(&mut welcome, &format!("cd {}\r", app.display()));
    pump(&mut welcome, |welcome| {
        (welcome.popup.as_ref()).is_some_and(|popup| popup.cwd == app)
    });
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
    terminal.draw(|frame| welcome.draw(frame)).unwrap();
    let screen: String = (terminal.backend().buffer().content().iter())
        .map(|cell| cell.symbol())
        .collect();
    assert!(screen.contains(" Open ~/code/app ^O "), "{screen}");
    let ctrl_o = event::KeyEvent::new(KeyCode::Char('o'), KeyModifiers::CONTROL);
    assert_eq!(
        welcome.handle(Event::Key(ctrl_o)),
        Break(Some(Choice::Folder(app.clone())))
    );
    let button = (welcome.popup.as_ref().unwrap().button.rect(0)).unwrap();
    let click = event::MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: button.x,
        row: button.y,
        modifiers: KeyModifiers::NONE,
    };
    assert_eq!(
        welcome.handle(Event::Mouse(click)),
        Break(Some(Choice::Folder(app)))
    );

    let esc = event::KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
    assert_eq!(welcome.handle(Event::Key(esc)), Continue(()));
    assert!(welcome.popup.is_none(), "Esc closes it, back on the list");
    assert_eq!(welcome.open(), Continue(()));
    type_keys(&mut welcome, "exit\r");
    pump(&mut welcome, |welcome| welcome.popup.is_none());
}

fn key(code: KeyCode, modifiers: KeyModifiers) -> Event {
    Event::Key(event::KeyEvent::new(code, modifiers))
}

fn selected(welcome: &Welcome) -> &Row {
    &welcome.rows[welcome.list.selected().unwrap()]
}

/// Draws the welcome on a `width` by `height` screen and returns its rows of text.
fn draw_text(welcome: &mut Welcome, width: u16, height: u16) -> Vec<String> {
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| welcome.draw(frame)).unwrap();
    let buffer = terminal.backend().buffer();
    (0..height)
        .map(|y| {
            let row: String = (0..width).map(|x| buffer[(x, y)].symbol()).collect();
            row.trim_end().to_owned()
        })
        .collect()
}

#[test]
fn paths_under_home_are_written_with_a_tilde() {
    let home = Path::new("/home/ada");
    assert_eq!(tilde(home, home), "~");
    assert_eq!(tilde(&home.join("code/app"), home), "~/code/app");
    assert_eq!(tilde(Path::new("/srv/app"), home), "/srv/app");
    assert_eq!(
        tilde(Path::new("/home/adam/app"), home),
        "/home/adam/app",
        "a folder whose name only starts the same isn't under it"
    );
}

#[test]
fn esc_clears_what_is_typed_before_it_quits_and_ctrl_q_or_c_quit_at_once() {
    let home = temp_dir("esc");
    let projects = vec![(home.join("app"), "recent"), (home.join("web"), "git")];
    let mut welcome = Welcome::new(home.clone(), projects, false);
    type_keys(&mut welcome, "zzz");
    assert_eq!(welcome.rows[0], Row::Nothing, "nothing matches");
    let esc = key(KeyCode::Esc, KeyModifiers::NONE);
    assert_eq!(welcome.handle(esc.clone()), Continue(()));
    assert_eq!(welcome.input.text(), "", "the first Esc clears the field");
    assert_eq!(welcome.rows[0], Row::Folder(home.join("app"), "recent"));
    assert_eq!(welcome.handle(esc), Break(None), "the second quits");

    for c in ['q', 'c'] {
        let mut welcome = Welcome::new(home.clone(), Vec::new(), false);
        type_keys(&mut welcome, "abc");
        let ctrl = key(KeyCode::Char(c), KeyModifiers::CONTROL);
        assert_eq!(welcome.handle(ctrl), Break(None), "Ctrl+{c}");
    }
}

#[test]
fn ctrl_t_opens_a_terminal_only_in_the_kalipso_window() {
    let home = temp_dir("ctrl-t");
    let mut welcome = Welcome::new(home.clone(), Vec::new(), false);
    let ctrl_t = key(KeyCode::Char('t'), KeyModifiers::CONTROL);
    assert_eq!(welcome.handle(ctrl_t.clone()), Continue(()));
    assert_eq!(welcome.input.text(), "", "and it types nothing");
    let mut welcome = Welcome::new(home, Vec::new(), true);
    assert_eq!(welcome.handle(ctrl_t), Break(Some(Choice::Terminal)));
}

#[test]
fn released_keys_are_ignored_and_a_paste_loses_its_line_breaks() {
    let home = temp_dir("paste");
    fs::create_dir_all(home.join("code")).unwrap();
    let mut welcome = Welcome::new(home.clone(), Vec::new(), false);
    let mut release = event::KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE);
    release.kind = KeyEventKind::Release;
    assert_eq!(welcome.handle(Event::Key(release)), Continue(()));
    assert_eq!(welcome.input.text(), "");

    let pasted = format!("{}/co\r\n", home.display());
    assert_eq!(welcome.handle(Event::Paste(pasted)), Continue(()));
    assert_eq!(welcome.input.text(), format!("{}/co", home.display()));
    assert_eq!(
        welcome.rows[0],
        Row::Folder(home.join("code"), ""),
        "it filters at once"
    );
    assert_eq!(
        welcome.handle(key(KeyCode::Enter, KeyModifiers::NONE)),
        Break(Some(Choice::Folder(home.join("code"))))
    );
}

#[test]
fn page_keys_and_the_wheel_move_the_selection_past_headings() {
    let home = temp_dir("page");
    let mut welcome = Welcome::new(home, Vec::new(), false);
    let last = welcome.rows.len() - 1;
    assert_eq!(
        welcome.handle(key(KeyCode::PageDown, KeyModifiers::NONE)),
        Continue(())
    );
    // With no list drawn yet a page is one row: from Nothing to the shell.
    assert_eq!(*selected(&welcome), Row::Shell);
    welcome.list_area = Rect::new(0, 0, 80, 10);
    assert_eq!(
        welcome.handle(key(KeyCode::PageDown, KeyModifiers::NONE)),
        Continue(())
    );
    assert!(
        matches!(selected(&welcome), Row::Link(_)),
        "headings are passed over"
    );
    for _ in 0..10 {
        assert_eq!(
            welcome.handle(key(KeyCode::PageDown, KeyModifiers::NONE)),
            Continue(())
        );
    }
    assert_eq!(
        welcome.list.selected(),
        Some(last),
        "it stops at the last link"
    );
    assert_eq!(welcome.rows[last], Row::Link(LINKS.len() - 1));
    for _ in 0..10 {
        assert_eq!(
            welcome.handle(key(KeyCode::PageUp, KeyModifiers::NONE)),
            Continue(())
        );
    }
    assert_eq!(welcome.list.selected(), Some(0));

    let wheel = |kind| {
        Event::Mouse(event::MouseEvent {
            kind,
            column: 0,
            row: 0,
            modifiers: KeyModifiers::NONE,
        })
    };
    assert_eq!(
        welcome.handle(wheel(MouseEventKind::ScrollDown)),
        Continue(())
    );
    assert_eq!(*selected(&welcome), Row::Shell);
    assert_eq!(
        welcome.handle(wheel(MouseEventKind::ScrollUp)),
        Continue(())
    );
    assert_eq!(welcome.list.selected(), Some(0));
}

#[test]
fn a_click_opens_the_row_under_it_but_not_a_heading_or_outside_the_list() {
    let home = temp_dir("click");
    let projects = vec![(home.join("a"), "recent"), (home.join("b"), "git")];
    let mut welcome = Welcome::new(home.clone(), projects, false);
    draw_text(&mut welcome, 80, 40);
    let list = welcome.list_area;
    let click = |row| {
        Event::Mouse(event::MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: list.x + 2,
            row,
            modifiers: KeyModifiers::NONE,
        })
    };
    assert_eq!(
        welcome.row_at(list.x, list.y + 3),
        None,
        "the gap is a heading"
    );
    assert_eq!(
        welcome.row_at(list.x, list.y.saturating_sub(1)),
        None,
        "above the list"
    );
    assert_eq!(welcome.handle(click(list.y + 3)), Continue(()));
    assert_eq!(
        welcome.handle(click(list.y + 1)),
        Break(Some(Choice::Folder(home.join("b")))),
        "the second folder"
    );
    // A link opens in the browser (not in tests) and says so.
    let first_link = welcome
        .rows
        .iter()
        .position(|r| *r == Row::Link(0))
        .unwrap();
    assert_eq!(
        welcome.handle(click(list.y + first_link as u16)),
        Continue(())
    );
    assert_eq!(
        welcome.message.as_deref(),
        Some("Opening https://kalipso.sh/tutorials/first-session/")
    );
    assert_eq!(
        welcome.handle(key(KeyCode::Down, KeyModifiers::NONE)),
        Continue(())
    );
    assert_eq!(welcome.message, None, "the next key clears the message");
}

#[test]
fn it_draws_the_version_the_field_hint_the_rows_and_the_keys() {
    let home = temp_dir("draw");
    let projects = vec![(home.join("code/app"), "recent")];
    let mut welcome = Welcome::new(home.clone(), projects, false);
    let rows = draw_text(&mut welcome, 100, 40);
    let version = concat!("Kalipso v", env!("CARGO_PKG_VERSION"));
    assert!(rows[1].starts_with(version), "{}", rows[1]);
    assert!(rows[1].ends_with("Multi-agent open-source IDE for the terminal"));
    assert_eq!(
        rows[3],
        "Open a folder › a path like ~/code/app, or a word to find a project"
    );
    assert!(rows[5].starts_with("  ~/code/app"));
    assert!(
        rows[5].ends_with("recent"),
        "the tag on the right: {}",
        rows[5]
    );
    assert_eq!(rows[6], format!("  {SHELL}"));
    assert_eq!(rows[8], "Learn on kalipso.sh");
    assert!(rows[9].starts_with("  Tutorial  Your first session"));
    assert!(
        rows[9].ends_with("kalipso.sh/tutorials/first-session/"),
        "{}",
        rows[9]
    );
    assert_eq!(rows[39], "↑↓ move  Enter open  Tab complete  Esc quit");

    let mut welcome = Welcome::new(home.clone(), Vec::new(), true);
    let rows = draw_text(&mut welcome, 100, 40);
    assert_eq!(
        rows[5],
        "  No projects yet: type a folder's path to open it"
    );
    assert!(rows[7].starts_with("  Terminal: just a shell, no project"));
    assert!(rows[7].ends_with("Ctrl+T"));
    assert!(rows[39].contains("Ctrl+T terminal  Esc quit"));
    type_keys(&mut welcome, "zz");
    let rows = draw_text(&mut welcome, 100, 40);
    assert_eq!(rows[3], "Open a folder › zz");
    assert_eq!(rows[5], "  No folder matches");
}

#[test]
fn a_wide_screen_centers_a_hundred_columns_and_a_narrow_one_still_draws() {
    let home = temp_dir("narrow");
    let many: Vec<_> = (0..12)
        .map(|n| (home.join(format!("p{n}")), "git"))
        .collect();
    let mut welcome = Welcome::new(home.clone(), many, false);
    let rows = draw_text(&mut welcome, 140, 40);
    assert!(
        rows[1].starts_with(&" ".repeat(20)),
        "centered: {}",
        rows[1]
    );
    let more = rows
        .iter()
        .find(|row| row.contains("… and 2 more"))
        .unwrap();
    assert!(more.contains("type to find them"));
    for (width, height) in [(1, 1), (10, 5), (30, 8)] {
        draw_text(&mut welcome, width, height);
    }
}
