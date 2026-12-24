//! Unit tests for `src/agents/claude.rs`. Compiled as its `tests` module through the `#[path]` there, so
//! they reach private items.

use super::*;
use crate::app::Event;
use crate::panes::term::{Kind, Term, spawn};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

fn dir(name: &str) -> PathBuf {
    crate::test_support::dir(&format!("claude-{name}"))
}

fn script(path: &Path, body: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// A tab's environment, with a fixed PATH and HOME so the real claude on this machine never
/// starts.
fn env(home: &Path, shell: &str, path: &str) -> Vec<(String, String)> {
    vec![
        ("HOME".to_owned(), home.display().to_string()),
        ("PATH".to_owned(), path.to_owned()),
        ("SHELL".to_owned(), shell.to_owned()),
    ]
}

fn start(command: CommandBuilder) -> (Term, mpsc::Receiver<Event>) {
    let (tx, rx) = mpsc::sync_channel(256);
    (spawn(command, Kind::Claude, 1, (24, 100), tx).unwrap(), rx)
}

fn run(
    program: &str,
    install: &str,
    home: &Path,
    shell: &str,
    path: &str,
) -> (Term, mpsc::Receiver<Event>) {
    start(command(
        program,
        "Fake",
        install,
        home,
        &env(home, shell, path),
    ))
}

fn run_claude(home: &Path, shell: &str, path: &str) -> (Term, mpsc::Receiver<Event>) {
    let new = ("4f1c", false);
    start(launch(home, &env(home, shell, path), DEFAULT, new, None))
}

/// Types `text` and presses Enter.
fn answer(term: &mut Term, text: &str) {
    let mut scroll = false;
    for c in text.chars() {
        term.on_key(
            KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE),
            &mut scroll,
        );
    }
    term.on_key(
        KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        &mut scroll,
    );
}

fn exits(term: &mut Term, rx: &mpsc::Receiver<Event>) -> bool {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(Event::PtyOutput { bytes, .. }) => term.feed(&bytes),
            Ok(Event::PtyExit { id }) if id == term.id() => return true,
            _ => {}
        }
    }
    false
}

/// An installer that leaves a working `fakecli` in ~/.local/bin.
const FAKE_INSTALL: &str = "mkdir -p \"$HOME/.local/bin\" && printf '#!/bin/sh\\necho now running $*; sleep 5\\n' >\"$HOME/.local/bin/fakecli\" && chmod +x \"$HOME/.local/bin/fakecli\"";

fn wait_for(term: &mut Term, rx: &mpsc::Receiver<Event>, wanted: &str) -> bool {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if let Ok(Event::PtyOutput { bytes, .. }) = rx.recv_timeout(Duration::from_millis(100)) {
            term.feed(&bytes);
        }
        if term.contents().contains(wanted) {
            return true;
        }
    }
    false
}

#[test]
fn runs_claude_in_the_project_with_opus_at_xhigh_effort() {
    let home = dir("installed");
    script(
        &home.join(".local/bin/claude"),
        "echo \"fake claude in $(pwd) with $*\"; sleep 5",
    );
    let (mut term, rx) = run_claude(&home, "/bin/sh", "/usr/bin:/bin");
    let wanted = format!(
        "fake claude in {} with --model claude-opus-5-5 --effort xhigh",
        home.display()
    );
    assert!(wait_for(&mut term, &rx, &wanted), "{}", term.contents());
}

#[test]
fn finds_claude_where_only_the_interactive_shell_knows() {
    let home = dir("shell-path");
    script(
        &home.join("nvm/claude"),
        "echo \"nvm claude with $*\"; sleep 5",
    );
    // Stands in for a shell whose config adds nvm's folder to PATH.
    let shell = home.join("shell");
    script(
        &shell,
        &format!("PATH={}/nvm:$PATH exec /bin/sh \"$@\"", home.display()),
    );
    let (mut term, rx) = run_claude(&home, &shell.display().to_string(), "/usr/bin:/bin");
    assert!(
        wait_for(&mut term, &rx, "nvm claude with --model claude-opus-5-5"),
        "{}",
        term.contents()
    );
}

#[test]
fn prefers_the_users_path_to_local_bin() {
    let home = dir("path-order");
    script(&home.join(".local/bin/claude"), "echo local copy; sleep 5");
    script(&home.join("bin/claude"), "echo chosen copy; sleep 5");
    let path = format!("{}/bin:/usr/bin:/bin", home.display());
    let (mut term, rx) = run_claude(&home, "/bin/sh", &path);
    assert!(
        wait_for(&mut term, &rx, "chosen copy"),
        "{}",
        term.contents()
    );
}

#[test]
fn offers_the_official_installer_and_runs_it_on_yes() {
    let home = dir("install");
    let env = env(&home, "/bin/sh", "/usr/bin:/bin");
    let mut command = command("fakecli", "Fake", FAKE_INSTALL, &home, &env);
    command.arg("--model");
    let (mut term, rx) = start(command);
    assert!(
        wait_for(&mut term, &rx, "Fake isn't installed"),
        "{}",
        term.contents()
    );
    // The prompt can arrive a line at a time, so wait for this line too.
    assert!(
        wait_for(&mut term, &rx, "mkdir -p"),
        "shows the install command: {}",
        term.contents()
    );
    answer(&mut term, "y");
    assert!(
        wait_for(&mut term, &rx, "now running --model"),
        "its arguments reach it once installed: {}",
        term.contents()
    );
}

#[test]
fn enter_alone_closes_the_tab_without_installing() {
    let home = dir("install-declined");
    let (mut term, rx) = run("fakecli", FAKE_INSTALL, &home, "/bin/sh", "/usr/bin:/bin");
    assert!(
        wait_for(&mut term, &rx, "Fake isn't installed"),
        "{}",
        term.contents()
    );
    answer(&mut term, "");
    assert!(exits(&mut term, &rx), "{}", term.contents());
    assert!(!home.join(".local/bin/fakecli").exists());
}

#[test]
fn says_when_the_installer_fails() {
    let home = dir("install-fails");
    let (mut term, rx) = run("fakecli", "false", &home, "/bin/sh", "/usr/bin:/bin");
    assert!(
        wait_for(&mut term, &rx, "isn't installed"),
        "{}",
        term.contents()
    );
    answer(&mut term, "y");
    assert!(
        wait_for(&mut term, &rx, "Fake didn't install"),
        "{}",
        term.contents()
    );
}

#[test]
fn a_tab_starts_its_conversation_under_its_id_and_resumes_a_saved_one() {
    let claude = dir("continue");
    let root = Path::new("/home/me/my.project_x");
    assert_eq!(
        latest_conversation(&claude, root),
        None,
        "Claude never ran there"
    );
    let saved = claude.join("projects/-home-me-my-project-x");
    fs::create_dir_all(&saved).unwrap();
    assert_eq!(
        latest_conversation(&claude, root),
        None,
        "an empty folder has none"
    );
    let old = fs::File::create(saved.join("0ld.jsonl")).unwrap();
    old.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(9))
        .unwrap();
    fs::write(saved.join("4f1c.jsonl"), "{}\n").unwrap();
    assert_eq!(latest_conversation(&claude, root).as_deref(), Some("4f1c"));
    assert_eq!(
        conversation(&claude, root, "4f1c"),
        saved.join("4f1c.jsonl")
    );

    let words = |command: CommandBuilder| -> String {
        let argv = command.get_argv().iter().map(|arg| arg.to_string_lossy());
        argv.collect::<Vec<_>>().join(" ")
    };
    let resumed = words(launch(root, &[], DEFAULT, ("4f1c", true), None));
    assert!(
        resumed.ends_with("--effort xhigh --resume 4f1c"),
        "{resumed}"
    );
    let new = words(launch(root, &[], DEFAULT, ("9a2b", false), None));
    assert!(new.ends_with("--session-id 9a2b"), "{new}");
    assert!(new.contains("--model claude-opus-5-5 --effort xhigh"));
    let picked = launch(
        root,
        &[],
        ("claude-sonnet-5-5", "high"),
        ("9a2b", false),
        None,
    );
    assert!(words(picked).contains("--model claude-sonnet-5-5 --effort high"));
    let asked = launch(root, &[], DEFAULT, ("9a2b", false), Some("Review it"));
    assert_eq!(
        asked.get_argv().last().unwrap(),
        "Review it",
        "the prompt is the first message"
    );

    let codex = &AGENTS[0];
    assert!(words(agent(codex, root, &[], true)).ends_with(" resume --last"));
    assert!(!words(agent(codex, root, &[], false)).contains("resume"));
    let goose = AGENTS.iter().find(|a| a.program == "goose").unwrap();
    assert!(words(agent(goose, root, &[], false)).ends_with(" session"));
    assert!(words(agent(goose, root, &[], true)).ends_with(" session --resume"));

    let id = new_id();
    let parts: Vec<usize> = id.split('-').map(str::len).collect();
    assert_eq!(parts, [8, 4, 4, 4, 12], "{id}");
    assert!(
        id[14..].starts_with('4') && "89ab".contains(&id[19..20]),
        "{id}"
    );
    assert_ne!(id, new_id());
    assert!(is_id(&id) && !is_id("--dangerously-skip-permissions") && !is_id(""));
}

#[test]
fn the_agents_page_names_every_agent_and_its_installer() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/docs/agents.md");
    // Pipes are escaped in its tables.
    let page = fs::read_to_string(path).unwrap().replace("\\|", "|");
    for agent in AGENTS.iter() {
        let program = format!("`{}", agent.program); // Its arguments may follow.
        assert!(page.contains(&program), "docs/agents.md lacks {program}");
        assert!(
            page.contains(agent.install),
            "docs/agents.md lacks {}",
            agent.install
        );
    }
    assert!(
        page.contains(INSTALL),
        "docs/agents.md lacks Claude Code's installer"
    );
}

/// A command's words, as text.
fn argv(command: &CommandBuilder) -> Vec<String> {
    (command.get_argv().iter())
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect()
}

#[test]
fn folder_names_make_everything_but_ascii_letters_and_digits_a_dash() {
    assert_eq!(
        folder_name(Path::new("/home/me/my.project_x")),
        "-home-me-my-project-x"
    );
    assert_eq!(folder_name(Path::new("/srv/App2")), "-srv-App2");
    assert_eq!(
        folder_name(Path::new("/a b/café")),
        "-a-b-caf-",
        "a space and an accented letter are one dash each"
    );
}

#[test]
fn a_conversation_is_saved_in_its_projects_folder_by_its_id() {
    assert_eq!(
        conversation(Path::new("/c"), Path::new("/a b"), "4f1c"),
        Path::new("/c/projects/-a-b/4f1c.jsonl")
    );
}

#[test]
fn the_latest_conversation_is_the_newest_jsonl_file_only() {
    let claude = dir("latest-others");
    let root = Path::new("/work/app");
    let saved = claude.join("projects/-work-app");
    fs::create_dir_all(&saved).unwrap();
    let old = fs::File::create(saved.join("a1.jsonl")).unwrap();
    old.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(9))
        .unwrap();
    fs::write(saved.join("notes.txt"), "newer, but not a conversation").unwrap();
    fs::write(saved.join("b2.json"), "{}").unwrap();
    assert_eq!(
        latest_conversation(&claude, root).as_deref(),
        Some("a1"),
        "other files don't count, however new"
    );
    assert_eq!(
        latest_conversation(&claude, Path::new("/work/other")),
        None,
        "another project's folder isn't looked at"
    );
}

#[test]
fn ids_are_hex_digits_and_dashes_that_cannot_pass_as_an_option() {
    for id in ["4f1c", "ABCDEF", "4f1c-", "0", "4f1c-9a2b-0000"] {
        assert!(is_id(id), "{id:?} is an id");
    }
    for odd in [
        "", "-4f1c", "--resume", "g", "4f1c 9", "../x", "4f1c\n", "4f1c;rm",
    ] {
        assert!(!is_id(odd), "{odd:?} isn't an id");
    }
}

#[test]
fn new_ids_are_unique_lowercase_version_4_uuids() {
    let mut seen = std::collections::HashSet::new();
    for _ in 0..200 {
        let id = new_id();
        assert!(is_id(&id), "{id}");
        assert_eq!(id.len(), 36, "{id}");
        assert!(
            id.chars()
                .all(|c| c == '-' || c.is_ascii_digit() || c.is_ascii_lowercase()),
            "lowercase: {id}"
        );
        assert_eq!(&id[14..15], "4", "version 4: {id}");
        assert!("89ab".contains(&id[19..20]), "the RFC 4122 variant: {id}");
        assert!(seen.insert(id.clone()), "{id} came twice");
    }
}

#[test]
fn a_claude_tab_runs_the_launcher_in_the_project_with_its_words_in_order() {
    let root = Path::new("/work/app");
    let env = [("KALIPSO_X".to_owned(), "1".to_owned())];
    let command = launch(
        root,
        &env,
        ("claude-haiku-5-5", "low"),
        ("9a2b", false),
        Some("hi"),
    );
    assert_eq!(
        argv(&command),
        [
            "/bin/sh",
            "-c",
            LAUNCH,
            "kalipso",
            "claude",
            "Claude Code",
            INSTALL,
            "--model",
            "claude-haiku-5-5",
            "--effort",
            "low",
            "--session-id",
            "9a2b",
            "hi",
        ]
    );
    assert_eq!(
        command.get_cwd().map(Path::new),
        Some(root),
        "it starts in the project"
    );
    assert_eq!(
        command
            .get_env("KALIPSO_X")
            .and_then(|value| value.to_str()),
        Some("1"),
        "the tab's environment is added"
    );
}

#[test]
fn every_agent_has_its_own_label_program_and_installer() {
    let mut labels = std::collections::HashSet::new();
    let mut programs = std::collections::HashSet::new();
    for agent in AGENTS.iter() {
        assert!(labels.insert(agent.label), "{} twice", agent.label);
        assert!(programs.insert(agent.program), "{} twice", agent.program);
        assert!(
            !agent.program.is_empty() && !agent.program.contains(char::is_whitespace),
            "{}: a program is one word",
            agent.label
        );
        assert_ne!(agent.program, "claude", "Claude Code has its own launch");
        assert!(
            !agent.install.is_empty(),
            "{} has an installer",
            agent.label
        );
    }
    assert!(MODELS.contains(&DEFAULT.0), "the default model is offered");
    assert!(
        EFFORTS.contains(&DEFAULT.1),
        "the default effort is offered"
    );
}

#[test]
fn an_agent_tab_runs_its_program_with_its_own_arguments() {
    let root = Path::new("/work/app");
    let env = [("KALIPSO_X".to_owned(), "1".to_owned())];
    let amp = AGENTS.iter().find(|a| a.program == "amp").unwrap();
    let fixed = [
        "/bin/sh",
        "-c",
        LAUNCH,
        "kalipso",
        "amp",
        "Amp",
        amp.install,
    ];
    assert_eq!(
        argv(&agent(amp, root, &env, true)),
        fixed,
        "Amp can't resume, so a reopened tab starts it bare"
    );
    let droid = AGENTS.iter().find(|a| a.program == "droid").unwrap();
    let resumed = agent(droid, root, &env, true);
    assert_eq!(argv(&resumed)[7..], ["--resume"]);
    assert_eq!(
        argv(&agent(droid, root, &env, false)).len(),
        7,
        "a new one is bare"
    );
    assert_eq!(
        resumed.get_cwd().map(Path::new),
        Some(root),
        "it starts in the project"
    );
    assert_eq!(
        resumed
            .get_env("KALIPSO_X")
            .and_then(|value| value.to_str()),
        Some("1")
    );
}

#[test]
fn a_reopened_agent_tab_reaches_its_program_with_the_resume_flags() {
    let home = dir("agent-resume");
    script(
        &home.join("bin/codex"),
        "echo \"fake codex with $*\"; sleep 5",
    );
    let path = format!("{}/bin:/usr/bin:/bin", home.display());
    let codex = AGENTS.iter().find(|a| a.program == "codex").unwrap();
    let (mut term, rx) = start(agent(codex, &home, &env(&home, "/bin/sh", &path), true));
    assert!(
        wait_for(&mut term, &rx, "fake codex with resume --last"),
        "{}",
        term.contents()
    );
}

#[test]
fn a_reopened_shell_resumes_the_agent_it_ran_and_nothing_else() {
    assert_eq!(
        resume_command("claude").as_deref(),
        Some("claude --continue")
    );
    assert_eq!(
        resume_command("codex").as_deref(),
        Some("codex resume --last")
    );
    assert_eq!(
        resume_command("aider").as_deref(),
        Some("aider --restore-chat-history")
    );
    // Amp starts a new thread, and other programs aren't agents.
    for other in ["amp", "vim", "npm", "zsh", "", "claude; rm -rf ~"] {
        assert_eq!(resume_command(other), None, "{other}");
    }
    for agent in AGENTS.iter().filter(|agent| !agent.resume.is_empty()) {
        let command = resume_command(agent.program).unwrap();
        assert_eq!(
            command,
            format!("{} {}", agent.program, agent.resume.join(" "))
        );
    }
}
