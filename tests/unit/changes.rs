//! Unit tests for `src/repo/changes.rs`. Compiled as its `tests` module through the `#[path]` there, so
//! they reach private items.

use super::*;
use std::fs;
use std::path::PathBuf;

fn repo(name: &str) -> PathBuf {
    let dir = crate::test_support::dir(&format!("changes-{name}"));
    sh(&dir, &["init", "-q", "-b", "main"]);
    sh(&dir, &["config", "user.name", "t"]);
    sh(&dir, &["config", "user.email", "t@example.com"]);
    sh(&dir, &["config", "commit.gpgsign", "false"]);
    dir
}

fn sh(dir: &Path, args: &[&str]) -> String {
    git(dir, args, None).unwrap_or_else(|err| panic!("git {args:?}: {err}"))
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

#[test]
fn plans_from_claude_are_checked_and_lose_their_attribution() {
    let chosen = strings(&["a.rs", "b.rs", "c.md"]);
    let raw = json!({"commits": [
        {"message": "feat(app): add a thing\n\nWhy it helps.\n\nCo-Authored-By: Claude <noreply@anthropic.com>\n🤖 Generated with [Claude Code](https://claude.com/claude-code)",
         "files": ["a.rs", "../etc/passwd"]},
        {"message": "fix: handle the edge", "files": ["a.rs", "b.rs"]},
        {"message": "docs: nothing chosen", "files": ["other.md"]}
    ]});
    let plan = clean_plan(&raw, &chosen).unwrap();
    assert_eq!(
        plan.commits.len(),
        2,
        "a commit with no chosen files is dropped"
    );
    assert_eq!(
        plan.commits[0].message,
        "feat(app): add a thing\n\nWhy it helps."
    );
    assert_eq!(
        plan.commits[0].files,
        ["a.rs"],
        "unchosen files never get in"
    );
    assert_eq!(plan.commits[1].files, ["b.rs"], "a file goes in one commit");
    assert_eq!(plan.left_out, ["c.md"]);
    assert!(plan.preview().contains("Left uncommitted"));

    let bad = json!({"commits": [{"message": "Added stuff", "files": ["a.rs"]}]});
    assert!(
        clean_plan(&bad, &chosen)
            .unwrap_err()
            .contains("Added stuff")
    );
    let breaking = json!({"commits": [{"message": "feat(api)!: drop v1", "files": ["a.rs"]}]});
    assert!(clean_plan(&breaking, &chosen).is_ok());
    assert!(clean_plan(&json!({"commits": []}), &chosen).is_err());
}

#[test]
fn replies_from_claude_print_mode_are_read() {
    let structured =
        r#"{"type":"result","is_error":false,"result":"","structured_output":{"title":"x"}}"#;
    assert_eq!(parse_reply(structured).unwrap()["title"], "x");
    let fenced = r#"{"type":"result","is_error":false,"result":"```json\n{\"title\":\"y\"}\n```"}"#;
    assert_eq!(parse_reply(fenced).unwrap()["title"], "y");
    let failed = r#"{"type":"result","is_error":true,"result":"Not logged in"}"#;
    assert!(parse_reply(failed).unwrap_err().contains("Not logged in"));
    assert!(parse_reply("oops").is_err());
}

#[test]
fn commits_take_only_their_files_and_keep_renames_whole() {
    let dir = repo("commit");
    for name in ["a.txt", "b.txt", "old.txt", "staged.txt", "gone.txt"] {
        fs::write(dir.join(name), format!("{name}\n")).unwrap();
    }
    sh(&dir, &["add", "."]);
    sh(&dir, &["commit", "-qm", "first"]);
    fs::write(dir.join("a.txt"), "2\n").unwrap();
    fs::write(dir.join("new file.txt"), "n\n").unwrap();
    fs::write(dir.join("staged.txt"), "2\n").unwrap();
    sh(&dir, &["add", "staged.txt"]);
    sh(&dir, &["mv", "old.txt", "renamed.txt"]);
    fs::remove_file(dir.join("gone.txt")).unwrap();

    let plan = Plan {
        commits: vec![
            Commit {
                message: "feat: add a file\n\nBody line.".into(),
                files: strings(&["a.txt", "new file.txt"]),
            },
            Commit {
                message: "refactor: rename and delete".into(),
                files: strings(&["renamed.txt", "gone.txt"]),
            },
        ],
        left_out: vec![],
    };
    assert_eq!(commit(&dir, &plan).unwrap(), "Made 2 commits.");
    let log = sh(&dir, &["log", "--format=%B%x00", "-2"]);
    assert_eq!(
        log,
        "refactor: rename and delete\n\0\nfeat: add a file\n\nBody line.\n\0\n"
    );
    let first = sh(&dir, &["show", "--name-status", "--format=", "HEAD~1"]);
    assert_eq!(first, "M\ta.txt\nA\tnew file.txt\n");
    let second = sh(&dir, &["show", "--name-status", "--format=", "-M", "HEAD"]);
    assert_eq!(second, "D\tgone.txt\nR100\told.txt\trenamed.txt\n");
    let status = sh(&dir, &["status", "--porcelain"]);
    assert_eq!(
        status, "M  staged.txt\n",
        "what else was staged stays staged"
    );

    let bad = Plan {
        commits: vec![Commit {
            message: "fix: nothing".into(),
            files: strings(&["missing.txt"]),
        }],
        left_out: vec![],
    };
    assert!(commit(&dir, &bad).is_err());
}

#[test]
fn cherry_picks_and_files_come_from_another_branch() {
    let dir = repo("pick");
    fs::write(dir.join("a.txt"), "1\n").unwrap();
    fs::write(dir.join("b.txt"), "1\n").unwrap();
    sh(&dir, &["add", "."]);
    sh(&dir, &["commit", "-qm", "first"]);
    sh(&dir, &["checkout", "-qb", "side"]);
    fs::write(dir.join("a.txt"), "side\n").unwrap();
    sh(&dir, &["commit", "-qam", "change a"]);
    let hash = sh(&dir, &["rev-parse", "--short", "HEAD"])
        .trim()
        .to_owned();
    fs::write(dir.join("b.txt"), "side\n").unwrap();
    sh(&dir, &["rm", "-q", "a.txt"]);
    sh(&dir, &["commit", "-qam", "change b, drop a"]);
    sh(&dir, &["checkout", "-q", "main"]);

    assert!(cherry_pick(&dir, "--help").is_err());
    assert_eq!(
        cherry_pick(&dir, &hash).unwrap(),
        format!("Cherry-picked {hash}.")
    );
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "side\n");
    assert!(cherry_pick(&dir, &hash).unwrap_err().contains("already"));

    assert_eq!(
        take_file(&dir, "side", "b.txt", false).unwrap(),
        "b.txt is now as on side."
    );
    assert_eq!(fs::read_to_string(dir.join("b.txt")).unwrap(), "side\n");
    assert_eq!(
        take_file(&dir, "side", "a.txt", true).unwrap(),
        "Deleted a.txt, as on side."
    );
    assert!(!dir.join("a.txt").exists());
    assert_eq!(
        sh(&dir, &["status", "--porcelain"]),
        "D  a.txt\nM  b.txt\n",
        "staged, as on the branch"
    );
    assert!(
        take_file(&dir, "side", "a.txt", true).is_ok(),
        "deleting what's already gone is fine"
    );
    assert_eq!(
        take_file(&dir, "-f", "b.txt", false).unwrap_err(),
        "Not a branch: -f"
    );
    assert!(
        take_file(&dir, "nope", "b.txt", false)
            .unwrap_err()
            .starts_with("git: ")
    );
    let missing = cherry_pick(&dir, "deadbeef").unwrap_err();
    assert!(
        missing.starts_with("git: ") && !missing.contains("conflicts"),
        "{missing}"
    );

    sh(&dir, &["reset", "-q", "--hard"]);
    fs::write(dir.join("b.txt"), "main\n").unwrap();
    sh(&dir, &["commit", "-qam", "b on main"]);
    let conflict = sh(&dir, &["rev-parse", "--short", "side"])
        .trim()
        .to_owned();
    assert_eq!(
        cherry_pick(&dir, &conflict).unwrap_err(),
        format!(
            "{conflict} conflicts. Fix the files under Merge conflicts, then run git cherry-pick --continue (or --abort) in a terminal tab."
        )
    );
    assert!(
        git(
            &dir,
            &["rev-parse", "-q", "--verify", "CHERRY_PICK_HEAD"],
            None
        )
        .is_ok(),
        "the pick is left open for the user to finish"
    );
}

#[test]
fn remote_branch_names_lose_the_remote() {
    let remotes = strings(&["origin/dev", "upstream/main"]);
    assert_eq!(on_remote("origin/dev", &remotes), "dev");
    assert_eq!(on_remote("feat/x", &remotes), "feat/x");
    assert!(review_prompt(&strings(&["a b.rs"]), None).contains("git diff HEAD -- 'a b.rs'"));
    assert!(review_prompt(&[], Some(("dev", "feat"))).contains("git diff dev...feat"));
    // Names are shell words, whatever they hold.
    let prompt = review_prompt(&[], Some(("dev", "x$(rm -rf ~)")));
    assert!(prompt.contains("`git log dev..'x$(rm -rf ~)'`"), "{prompt}");
    assert!(review_prompt(&[], Some(("abc^", "abc"))).contains("git diff 'abc^'...abc"));
    let prompt = review_prompt(&strings(&["it's.rs"]), None);
    assert!(
        prompt.contains(r"git diff HEAD -- 'it'\''s.rs'"),
        "{prompt}"
    );
}

#[test]
fn history_actions_tag_revert_reset_branch_and_switch() {
    let dir = repo("history-actions");
    let commit = |text: &str| {
        fs::write(dir.join("a.txt"), text).unwrap();
        sh(&dir, &["commit", "-qam", text]);
        sh(&dir, &["rev-parse", "--short", "HEAD"])
            .trim()
            .to_owned()
    };
    fs::write(dir.join("a.txt"), "").unwrap();
    sh(&dir, &["add", "."]);
    let one = commit("one");
    let two = commit("two");
    let read = || fs::read_to_string(dir.join("a.txt")).unwrap();
    let head = || {
        sh(&dir, &["rev-parse", "--short", "HEAD"])
            .trim()
            .to_owned()
    };

    assert_eq!(
        tag(&dir, "v1", &one).unwrap(),
        format!("Tagged {one} as v1.")
    );
    assert_eq!(
        sh(&dir, &["rev-parse", "--short", "v1^{commit}"]).trim(),
        one
    );
    assert_eq!(
        revert(&dir, &two, false).unwrap(),
        format!("Reverted {two}.")
    );
    assert_eq!(read(), "one");
    assert_eq!(
        reset(&dir, &two, "soft").unwrap(),
        format!("Reset to {two} (soft).")
    );
    assert_eq!(
        (head(), read()),
        (two.clone(), "one".to_owned()),
        "soft keeps the files"
    );
    assert_eq!(
        reset(&dir, &two, "hard").unwrap(),
        format!("Reset to {two} (hard).")
    );
    assert_eq!(read(), "two");

    assert_eq!(
        branch_at(&dir, "side", &one).unwrap(),
        format!("On the new branch side, at {one}.")
    );
    assert_eq!(sh(&dir, &["branch", "--show-current"]).trim(), "side");
    assert_eq!(read(), "one");
    assert_eq!(switch(&dir, "main").unwrap(), "On main.");
    assert_eq!(read(), "two");
    assert_eq!(
        switch(&dir, &format!("{one} (detached)")).unwrap(),
        format!("At {one}, on no branch.")
    );
    assert_eq!(sh(&dir, &["branch", "--show-current"]).trim(), "");
    assert_eq!(head(), one);

    let refused = [
        (branch_at(&dir, "-x", &one), "Not a branch name: -x"),
        (branch_at(&dir, "x", "HEAD"), "Not a commit: HEAD"),
        (tag(&dir, "a b", &one), "Not a branch name: a b"),
        (reset(&dir, "HEAD~1", "hard"), "Not a commit: HEAD~1"),
        (reset(&dir, &one, "--keep"), "Not a reset mode: --keep"),
        (switch(&dir, "--orphan"), "Not a branch name: --orphan"),
        (
            switch(&dir, "HEAD@{1} (detached)"),
            "Not a commit: HEAD@{1}",
        ),
        (revert(&dir, "--abort", false), "Not a commit: --abort"),
    ];
    for (result, said) in refused {
        assert_eq!(result.unwrap_err(), said);
    }
    assert_eq!(head(), one, "nothing refused moved anything");
}

#[test]
fn a_huge_diff_is_cut_between_characters_and_says_so() {
    assert_eq!(cut("small\n".to_owned()), "small\n");
    // Two-byte characters after one byte, so MAX_DIFF falls inside one.
    let text = format!("a{}", "é".repeat(MAX_DIFF));
    let cut = cut(text);
    let (kept, note) = cut.split_once('\n').unwrap();
    assert_eq!(kept.len(), MAX_DIFF - 1);
    assert!(kept.ends_with('é'));
    assert!(note.starts_with("[The rest of the diff is cut."), "{note}");
}

#[test]
fn previews_list_each_commit_with_its_files_then_what_was_left_out() {
    let mut plan = Plan {
        commits: vec![
            Commit {
                message: "feat: a\n\nWhy.".into(),
                files: strings(&["a.rs", "b.rs"]),
            },
            Commit {
                message: "fix: b".into(),
                files: strings(&["c.rs"]),
            },
        ],
        left_out: strings(&["d.rs"]),
    };
    assert_eq!(
        plan.preview(),
        "─── Commit 1 of 2 ───\n\nfeat: a\n\nWhy.\n\n    a.rs\n    b.rs\n\n\
         ─── Commit 2 of 2 ───\n\nfix: b\n\n    c.rs\n\n\
         ─── Left uncommitted ───\n\n    d.rs\n"
    );
    plan.left_out.clear();
    assert!(
        !plan.preview().contains("Left uncommitted"),
        "no section when everything is in a commit"
    );
    let draft = PrDraft {
        base: "main".into(),
        head: "feat/x".into(),
        title: "feat: x".into(),
        body: "## Summary\n\nIt does x.".into(),
    };
    assert_eq!(
        draft.preview(),
        "Pull request: feat/x → main\n\nfeat: x\n\n## Summary\n\nIt does x.\n"
    );
}

#[test]
fn commands_never_wait_for_a_terminal_and_claude_is_found_where_it_installs() {
    let dir = crate::test_support::dir("changes-command");
    let envs = |command: &Command| -> HashMap<String, Option<String>> {
        (command.get_envs())
            .map(|(key, value)| {
                let text = |s: &std::ffi::OsStr| s.to_string_lossy().into_owned();
                (text(key), value.map(text))
            })
            .collect()
    };
    let git_command = command("git", &dir);
    assert_eq!(git_command.get_current_dir(), Some(dir.as_path()));
    let set = envs(&git_command);
    for (key, value) in [
        ("GIT_TERMINAL_PROMPT", "0"),
        ("GIT_EDITOR", "true"),
        ("GH_PROMPT_DISABLED", "1"),
        ("GIT_LITERAL_PATHSPECS", "1"),
    ] {
        assert_eq!(set[key].as_deref(), Some(value), "{key}");
    }
    assert!(!set.contains_key("PATH"), "only claude's PATH changes");

    let claude = envs(&command("claude", &dir));
    let home = std::env::var("HOME").unwrap_or_default();
    let path = claude["PATH"].as_deref().unwrap();
    assert!(path.ends_with(&format!(":{home}/.local/bin")), "{path}");
    assert_eq!(
        claude["CLAUDECODE"], None,
        "not told it runs inside Claude Code"
    );

    // Its own session, so it has no terminal to ask questions on: it leads its process group.
    let ids = run("sh", &dir, &["-c", "echo $$ $(ps -o pgid= -p $$)"], None).unwrap();
    let ids: Vec<&str> = ids.split_whitespace().collect();
    assert_eq!(ids.len(), 2, "{ids:?}");
    assert_eq!(ids[0], ids[1], "the program leads a session of its own");
}

#[test]
fn programs_report_their_first_real_line_of_error() {
    let dir = crate::test_support::dir("changes-run");
    let shell = |script: &str| run("sh", &dir, &["-c", script], None);
    assert_eq!(
        run("kalipso-no-such-program", &dir, &[], None),
        Err("kalipso-no-such-program isn't installed".to_owned())
    );
    assert_eq!(
        shell("echo '\nhint: try this' >&2; echo '  the real problem  ' >&2; exit 1"),
        Err("sh: the real problem".to_owned()),
        "blank lines and hints are skipped"
    );
    assert_eq!(
        shell("echo out; exit 3"),
        Err("sh: out".to_owned()),
        "with nothing on stderr, what it printed"
    );
    assert_eq!(shell("exit 1"), Err("sh: it failed".to_owned()));
    assert_eq!(
        shell("echo out; echo noise >&2"),
        Ok("out\n".to_owned()),
        "a success is its output"
    );
    assert_eq!(
        run("cat", &dir, &[], Some("typed\n")),
        Ok("typed\n".to_owned())
    );
    let input = "x".repeat(1 << 20);
    assert_eq!(
        run("sh", &dir, &["-c", "echo early"], Some(&input)),
        Ok("early\n".to_owned()),
        "a program that answers before reading all its input can't stall it"
    );
}

#[test]
fn a_hook_that_says_no_stops_the_plan_and_says_how_far_it_got() {
    use std::os::unix::fs::PermissionsExt;
    let dir = repo("hook");
    // The repository's own hooks, whatever the user's git config says.
    sh(&dir, &["config", "core.hooksPath", ".git/hooks"]);
    for name in ["a.txt", "b.txt"] {
        fs::write(dir.join(name), "1\n").unwrap();
    }
    sh(&dir, &["add", "."]);
    sh(&dir, &["commit", "-qm", "first"]);
    let hook = dir.join(".git/hooks/pre-commit");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    let script = "#!/bin/sh\nif git diff --cached --name-only | grep -q b.txt; then\n\
                  echo 'hint: not this one' >&2\necho 'no b allowed' >&2\nexit 1\nfi\n";
    fs::write(&hook, script).unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    for name in ["a.txt", "b.txt"] {
        fs::write(dir.join(name), "2\n").unwrap();
    }
    let one = |message: &str, file: &str| Commit {
        message: message.into(),
        files: strings(&[file]),
    };
    let plan = Plan {
        commits: vec![one("feat: a", "a.txt"), one("feat: b", "b.txt")],
        left_out: vec![],
    };
    assert_eq!(
        commit(&dir, &plan).unwrap_err(),
        "Made 1 of 2 commits, then git: no b allowed"
    );
    assert_eq!(sh(&dir, &["log", "-1", "--format=%s"]), "feat: a\n");
    let only_b = Plan {
        commits: vec![one("feat: b", "b.txt")],
        left_out: vec![],
    };
    assert_eq!(
        commit(&dir, &only_b).unwrap_err(),
        "git: no b allowed",
        "the first commit failing says only why"
    );
    fs::remove_file(&hook).unwrap();
    assert_eq!(commit(&dir, &only_b).unwrap(), "Made 1 commit.");
}

#[test]
fn commits_from_a_subfolder_keep_renames_whole_and_paths_relative_to_it() {
    let dir = repo("subfolder");
    fs::create_dir(dir.join("pkg")).unwrap();
    fs::write(dir.join("pkg/old.txt"), "o\n").unwrap();
    fs::write(dir.join("top.txt"), "t\n").unwrap();
    sh(&dir, &["add", "."]);
    sh(&dir, &["commit", "-qm", "first"]);
    sh(&dir, &["mv", "pkg/old.txt", "pkg/new.txt"]);
    let pkg = dir.join("pkg");
    assert_eq!(
        rename_origins(&pkg),
        HashMap::from([("new.txt".to_owned(), "old.txt".to_owned())])
    );
    assert_eq!(
        rename_origins(&dir),
        HashMap::from([("pkg/new.txt".to_owned(), "pkg/old.txt".to_owned())])
    );
    assert!(
        rename_origins(&crate::test_support::dir("changes-no-repo")).is_empty(),
        "no repository, no renames"
    );

    let plan = Plan {
        commits: vec![Commit {
            message: "refactor: rename".into(),
            files: strings(&["new.txt"]),
        }],
        left_out: vec![],
    };
    assert_eq!(commit(&pkg, &plan).unwrap(), "Made 1 commit.");
    let shown = sh(&dir, &["show", "--name-status", "--format=", "-M", "HEAD"]);
    assert_eq!(shown, "R100\tpkg/old.txt\tpkg/new.txt\n");
    assert_eq!(sh(&dir, &["status", "--porcelain"]), "");
}

#[test]
fn a_mixed_reset_keeps_changes_unstaged_and_a_merge_reverts_against_its_first_parent() {
    let dir = repo("reset-mixed");
    let short = || {
        sh(&dir, &["rev-parse", "--short", "HEAD"])
            .trim()
            .to_owned()
    };
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    sh(&dir, &["add", "."]);
    sh(&dir, &["commit", "-qm", "one"]);
    let one = short();
    fs::write(dir.join("a.txt"), "two\n").unwrap();
    sh(&dir, &["commit", "-qam", "two"]);
    assert_eq!(
        reset(&dir, &one, "mixed").unwrap(),
        format!("Reset to {one} (mixed).")
    );
    assert_eq!(short(), one);
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "two\n");
    assert_eq!(sh(&dir, &["status", "--porcelain"]), " M a.txt\n");

    sh(&dir, &["commit", "-qam", "two again"]);
    sh(&dir, &["checkout", "-qb", "side"]);
    fs::write(dir.join("b.txt"), "b\n").unwrap();
    sh(&dir, &["add", "."]);
    sh(&dir, &["commit", "-qm", "side"]);
    sh(&dir, &["checkout", "-q", "main"]);
    fs::write(dir.join("c.txt"), "c\n").unwrap();
    sh(&dir, &["add", "."]);
    sh(&dir, &["commit", "-qm", "main"]);
    sh(&dir, &["merge", "-q", "--no-ff", "-m", "merged", "side"]);
    let merge = short();
    let refused = revert(&dir, &merge, false).unwrap_err();
    assert!(refused.contains("is a merge"), "{refused}");
    assert_eq!(
        revert(&dir, &merge, true).unwrap(),
        format!("Reverted {merge}.")
    );
    assert!(!dir.join("b.txt").exists(), "what side brought is undone");
    assert!(dir.join("c.txt").exists(), "main's own work stays");
}

#[test]
fn a_revert_that_conflicts_says_how_to_finish_it() {
    let dir = repo("revert-conflict");
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    sh(&dir, &["add", "."]);
    sh(&dir, &["commit", "-qm", "one"]);
    fs::write(dir.join("a.txt"), "two\n").unwrap();
    sh(&dir, &["commit", "-qam", "two"]);
    let two = sh(&dir, &["rev-parse", "--short", "HEAD"])
        .trim()
        .to_owned();
    fs::write(dir.join("a.txt"), "three\n").unwrap();
    sh(&dir, &["commit", "-qam", "three"]);
    assert_eq!(
        revert(&dir, &two, false).unwrap_err(),
        format!(
            "Reverting {two} conflicts. Fix the files under Merge conflicts, then run git revert --continue (or --abort) in a terminal tab."
        )
    );
}

#[test]
fn switching_to_a_remote_branch_makes_a_local_one_that_follows_it() {
    let dir = repo("track");
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    sh(&dir, &["add", "."]);
    sh(&dir, &["commit", "-qm", "first"]);
    // A remote that is never contacted, and a branch as a fetch would have left it.
    sh(
        &dir,
        &["remote", "add", "origin", "/nonexistent/kalipso-origin"],
    );
    sh(&dir, &["update-ref", "refs/remotes/origin/dev", "HEAD"]);
    assert_eq!(
        switch(&dir, "origin/dev (track)").unwrap(),
        "On dev, which follows origin/dev."
    );
    assert_eq!(sh(&dir, &["branch", "--show-current"]), "dev\n");
    assert_eq!(
        sh(&dir, &["rev-parse", "--abbrev-ref", "dev@{upstream}"]),
        "origin/dev\n"
    );
    assert_eq!(
        switch(&dir, "a b (track)").unwrap_err(),
        "Not a branch name: a b"
    );
    assert!(switch(&dir, "nope").unwrap_err().starts_with("git: "));
}

#[test]
fn init_and_clone_make_repositories() {
    let dir = crate::test_support::dir("changes-clone");
    let source = dir.join("source");
    fs::create_dir(&source).unwrap();
    assert_eq!(init(&source), Ok(String::new()));
    assert!(source.join(".git").is_dir());
    sh(&source, &["config", "user.name", "t"]);
    sh(&source, &["config", "user.email", "t@example.com"]);
    fs::write(source.join("a.txt"), "one\n").unwrap();
    sh(&source, &["add", "."]);
    sh(&source, &["commit", "-qm", "first"]);

    assert!(clone(&dir, source.to_str().unwrap(), "copy").is_ok());
    assert_eq!(fs::read_to_string(dir.join("copy/a.txt")).unwrap(), "one\n");
    let missing = dir.join("missing");
    let failed = clone(&dir, missing.to_str().unwrap(), "other").unwrap_err();
    assert!(failed.starts_with("git: fatal: "), "{failed}");
    assert!(!dir.join("other").exists());
}

#[test]
fn tests_never_ask_claude_and_drafts_check_their_branches_first() {
    let dir = repo("drafts");
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    sh(&dir, &["add", "."]);
    sh(&dir, &["commit", "-qm", "first"]);
    sh(&dir, &["checkout", "-qb", "side"]);
    fs::write(dir.join("b.txt"), "b\n").unwrap();
    sh(&dir, &["add", "."]);
    sh(&dir, &["commit", "-qm", "on side"]);
    sh(&dir, &["checkout", "-q", "main"]);

    let never = "Tests never ask the real Claude";
    assert_eq!(ask_claude(&dir, "hi", &json!({}), &[]).unwrap_err(), never);
    assert_eq!(plan_commits(&dir, &strings(&["a.txt"])).unwrap_err(), never);
    let draft = |base, head| draft_pr(&dir, base, head).map(|draft| draft.title);
    assert_eq!(
        draft("main", "main"),
        Err("main has no commits that main doesn't.".to_owned())
    );
    assert_eq!(
        draft("main", "nope"),
        Err("Can't read the commits".to_owned())
    );
    assert_eq!(
        draft("main", "-x"),
        Err("Can't read the commits".to_owned())
    );
    assert_eq!(
        draft("main", "side"),
        Err(never.to_owned()),
        "only then would it ask"
    );

    for (base, head) in [("main", "a b"), ("-x", "side")] {
        let draft = PrDraft {
            base: base.into(),
            head: head.into(),
            title: "feat: x".into(),
            body: String::new(),
        };
        assert_eq!(open_pr(&dir, &draft), Err("Not a branch".to_owned()));
    }
}

#[test]
fn odd_replies_fall_back_to_the_result_text_or_say_what_was_wrong() {
    let reply = |text: &str| parse_reply(text);
    assert_eq!(
        reply(r#"{"is_error":false,"result":"{\"a\":1}","structured_output":"text"}"#),
        Ok(json!({"a": 1})),
        "structured output that isn't an object"
    );
    assert_eq!(
        reply(r#"  {"result":"```\n{\"b\":2}\n```"}  "#),
        Ok(json!({"b": 2})),
        "a bare fence, and space around the reply"
    );
    assert_eq!(
        reply(r#"{"is_error":true,"result":"boom","structured_output":{"a":1}}"#),
        Err("Claude failed: boom".to_owned()),
        "an error wins over any output"
    );
    assert_eq!(
        reply(r#"{"is_error":false,"result":"I can't do that"}"#),
        Err("Claude didn't answer with JSON".to_owned())
    );
    assert_eq!(reply("  oops \n"), Err("Claude said: oops".to_owned()));
}

#[test]
fn attribution_lines_are_dropped_wherever_they_are() {
    let text = "  fix: x\n\nBody.\nco-authored-by: A <a@example.com>\n\
                Co-Authored-By: Claude <noreply@anthropic.com>\n🤖 made by a bot\n\
                This was Generated with CLAUDE code\nGenerated by hand\n\
                claude helped? no: kept\n  \n";
    assert_eq!(
        strip_attribution(text),
        "fix: x\n\nBody.\nGenerated by hand\nclaude helped? no: kept"
    );
    assert_eq!(strip_attribution("Co-Authored-By: x"), "");
}

#[test]
fn plans_need_a_list_of_commits_with_conventional_headers() {
    let chosen = strings(&["a.rs", "b.rs"]);
    let plan = |commits: Value| clean_plan(&json!({ "commits": commits }), &chosen);
    let none = Err("Claude planned no commits".to_owned());
    assert_eq!(clean_plan(&json!({}), &chosen).map(|_| ()), none);
    assert_eq!(plan(json!("x")).map(|_| ()), none);
    for (message, first) in [
        ("feat:x", "feat:x"),
        ("feat: ", "feat:"),
        ("feat(a)(b): x", "feat(a)(b): x"),
        ("feat(): x", "feat(): x"),
        ("123: x", "123: x"),
        ("feat(a\nb): x", "feat(a"),
        ("Co-Authored-By: Claude <noreply@anthropic.com>", ""),
    ] {
        assert_eq!(
            plan(json!([{"message": message, "files": ["a.rs"]}])).unwrap_err(),
            format!("Not a Conventional Commit: {first}"),
            "{message:?}"
        );
    }
    let good = json!({"message": "feat: fine", "files": ["a.rs"]});
    let bad = json!({"message": "nope", "files": ["b.rs"]});
    assert!(
        plan(json!([good, bad])).is_err(),
        "one bad message fails it all"
    );
    for message in ["Feat: x", "build(deps)!: bump it", "fix(a-b c): x"] {
        assert!(
            plan(json!([{"message": message, "files": ["a.rs"]}])).is_ok(),
            "{message}"
        );
    }

    let tidy = plan(json!([
        {"message": "feat: a", "files": ["a.rs", "a.rs", 1, null, "b.rs"]},
        {"message": "fix: b"},
    ]))
    .unwrap();
    assert_eq!(tidy.commits.len(), 1, "a commit with no files is dropped");
    assert_eq!(
        tidy.commits[0].files,
        ["a.rs", "b.rs"],
        "each file once, names only"
    );
    assert!(tidy.left_out.is_empty());
    assert_eq!(
        plan(json!([{"message": "fix: b"}])).unwrap_err(),
        "Claude put none of the files in a commit"
    );
}

#[test]
fn uncommitted_changes_read_as_diffs_new_files_binaries_and_deletions() {
    let dir = repo("uncommitted");
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    fs::write(dir.join("tracked-gone.txt"), "bye\n").unwrap();
    sh(&dir, &["add", "."]);
    sh(&dir, &["commit", "-qm", "first"]);
    fs::write(dir.join("a.txt"), "two\n").unwrap();
    fs::remove_file(dir.join("tracked-gone.txt")).unwrap();
    fs::write(dir.join("new.txt"), "hello\n").unwrap();
    fs::write(dir.join("bin.dat"), b"\xff\xfe").unwrap();

    let files = [
        "a.txt",
        "new.txt",
        "bin.dat",
        "never.txt",
        "tracked-gone.txt",
    ];
    let text = uncommitted_diff(&dir, &strings(&files));
    assert!(text.starts_with("diff --git a/a.txt b/a.txt\n"), "{text}");
    assert!(text.contains("-one\n+two\n"), "{text}");
    assert!(
        text.contains(
            "New file new.txt:\nhello\n\nNew binary file bin.dat\nnever.txt was deleted\n\
             diff --git a/tracked-gone.txt b/tracked-gone.txt\n"
        ),
        "in the order chosen: {text}"
    );
    assert!(
        text.ends_with("-bye\n"),
        "a tracked file that went is a diff: {text}"
    );

    for name in ["big1.txt", "big2.txt", "big3.txt"] {
        fs::write(dir.join(name), "x".repeat(100_000)).unwrap();
    }
    let big = uncommitted_diff(&dir, &strings(&["big1.txt", "big2.txt", "big3.txt"]));
    let note = "\n[The rest of the diff is cut. Judge it from the summary above.]\n";
    assert!(big.contains("New file big2.txt:"));
    assert!(!big.contains("big3.txt"), "it stops once it has enough");
    assert!(big.ends_with(note));
    assert_eq!(big.len(), MAX_DIFF + note.len());
}

#[test]
fn shell_words_are_quoted_only_when_they_need_it() {
    assert_eq!(shell_word("a-b_c./d"), "a-b_c./d");
    assert_eq!(shell_word(""), "''");
    assert_eq!(shell_word("a b"), "'a b'");
    assert_eq!(shell_word("it's"), r"'it'\''s'");
    assert_eq!(shell_word("$(x);y"), "'$(x);y'");
    assert_eq!(shell_word("é"), "'é'");
    let all = review_prompt(&[], None);
    assert!(
        all.starts_with(
            "Review all the uncommitted changes: read them with `git status` and `git diff HEAD`. "
        ),
        "{all}"
    );
    assert!(all.ends_with("Don't change any files until I ask."));
    let some = review_prompt(&strings(&["a.rs", "b c.rs"]), None);
    assert!(
        some.contains(
            "the uncommitted changes in a.rs, b c.rs: read them with `git diff HEAD -- a.rs 'b c.rs'`"
        ),
        "{some}"
    );
    assert_eq!(
        on_remote("origin/dev", &[]),
        "origin/dev",
        "not a known remote branch"
    );
}

#[test]
fn hashes_and_branch_names_are_checked_before_git_sees_them() {
    for hash in ["abc", "ABCdef0123", "0"] {
        assert_eq!(is_hash(hash), Ok(()), "{hash}");
    }
    for text in ["", "g1", "abc def", "HEAD", "-1"] {
        assert_eq!(is_hash(text), Err(format!("Not a commit: {text}")));
    }
    assert_eq!(is_branch("feat/x"), Ok(()));
    assert_eq!(is_branch("a b"), Err("Not a branch name: a b".to_owned()));
}
