//! Unit tests for `src/repo/git.rs`. Compiled as its `tests` module through the `#[path]` there, so
//! they reach private items.

use super::*;
use std::fs;

fn lines(text: &str) -> Vec<String> {
    text.split('\n').map(str::to_owned).collect()
}

fn marks(old: &str, new: &str) -> Vec<Mark> {
    line_marks(&lines(old), &lines(new))
}

#[test]
fn marks_tell_added_changed_and_deleted_lines_apart() {
    use Mark::{Added, Changed, Deleted, None};
    assert_eq!(marks("a\nb\nc", "a\nb\nc"), [None, None, None]);
    assert_eq!(marks("a\nb\nc", "a\nX\nc"), [None, Changed, None]);
    assert_eq!(marks("a\nc", "a\nb\nc"), [None, Added, None]);
    assert_eq!(marks("a\nb\nc", "a\nc"), [None, Deleted]);
    assert_eq!(
        marks("a\nb", "a"),
        [Deleted],
        "deleting the end marks the last line"
    );
    assert_eq!(
        marks("a\nb\nc", "a\nX\nY\nc"),
        [None, Changed, Added, None],
        "a longer replacement"
    );
    assert_eq!(marks("", "a"), [Changed]);
}

#[test]
fn separate_edits_stay_separate() {
    use Mark::{Added, Changed, None};
    let old = "1\n2\n3\n4\n5\n6";
    let new = "1\nX\n3\n4\nnew\n5\n6";
    assert_eq!(
        marks(old, new),
        [None, Changed, None, None, Added, None, None]
    );
}

#[test]
fn a_huge_changed_region_is_marked_whole_instead_of_stalling() {
    let old: Vec<String> = (0..3000).map(|i| format!("old {i}")).collect();
    let new: Vec<String> = (0..3000).map(|i| format!("new {i}")).collect();
    let started = std::time::Instant::now();
    let result = line_marks(&old, &new);
    assert!(result.iter().all(|mark| *mark == Mark::Changed));
    assert!(started.elapsed().as_secs() < 2);
}

pub fn run(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

pub fn repo(name: &str) -> PathBuf {
    let dir = crate::test_support::dir(&format!("git-{name}"));
    run(&dir, &["init", "-q"]);
    dir
}

#[test]
fn snapshot_reports_changes_and_base_text() {
    let dir = repo("snapshot");
    fs::create_dir(dir.join("sub")).unwrap();
    fs::write(dir.join("tracked.txt"), "one\n").unwrap();
    fs::write(dir.join("sub/old name.txt"), "x\n").unwrap();
    fs::write(dir.join("gone.txt"), "y\n").unwrap();
    fs::write(dir.join("clean.txt"), "z\n").unwrap();
    run(&dir, &["add", "."]);
    run(&dir, &["commit", "-qm", "first"]);

    fs::write(dir.join("tracked.txt"), "two\n").unwrap();
    fs::write(dir.join("new file.txt"), "n\n").unwrap();
    fs::remove_file(dir.join("gone.txt")).unwrap();
    run(&dir, &["mv", "sub/old name.txt", "sub/renamed.txt"]);

    let known = [
        (dir.join("tracked.txt"), None),
        (dir.join("new file.txt"), None),
    ];
    let snapshot = snapshot(&dir, &known).unwrap();
    let changes = &snapshot.changes;
    assert_eq!(changes[&dir.join("tracked.txt")], Change::Modified);
    assert_eq!(changes[&dir.join("new file.txt")], Change::Added);
    assert_eq!(changes[&dir.join("gone.txt")], Change::Modified);
    assert_eq!(changes[&dir.join("sub/renamed.txt")], Change::Modified);
    assert!(
        !changes.contains_key(&dir.join("sub/old name.txt")),
        "the old name of a rename isn't an entry"
    );
    assert!(!changes.contains_key(&dir.join("clean.txt")));
    assert!(snapshot.head.is_some());
    assert_eq!(
        snapshot.bases[0],
        (dir.join("tracked.txt"), Some("one\n".to_owned()))
    );
    assert_eq!(snapshot.bases[1], (dir.join("new file.txt"), None));
}

#[test]
fn bases_load_only_when_head_moved() {
    let dir = repo("head");
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    run(&dir, &["add", "."]);
    run(&dir, &["commit", "-qm", "first"]);
    let first = snapshot(&dir, &[]).unwrap().head;
    assert!(
        snapshot(&dir, &[(dir.join("a.txt"), first.clone())])
            .unwrap()
            .bases
            .is_empty()
    );

    fs::write(dir.join("a.txt"), "two\n").unwrap();
    run(&dir, &["commit", "-qam", "second"]);
    let moved = snapshot(&dir, &[(dir.join("a.txt"), first.clone())]).unwrap();
    assert_ne!(moved.head, first);
    assert_eq!(moved.bases[0].1.as_deref(), Some("two\n"));
}

#[test]
fn a_subfolder_project_gets_correct_paths_and_a_repo_without_commits_works() {
    let dir = repo("subfolder");
    fs::create_dir(dir.join("pkg")).unwrap();
    fs::write(dir.join("pkg/a.txt"), "one\n").unwrap();
    let empty = snapshot(&dir, &[(dir.join("pkg/a.txt"), None)]).unwrap();
    assert_eq!(empty.head, None);
    assert!(empty.bases.is_empty());
    assert_eq!(empty.changes[&dir.join("pkg/a.txt")], Change::Added);

    run(&dir, &["add", "."]);
    run(&dir, &["commit", "-qm", "first"]);
    fs::write(dir.join("pkg/a.txt"), "two\n").unwrap();
    let root = dir.join("pkg");
    let inner = snapshot(&root, &[(root.join("a.txt"), None)]).unwrap();
    assert_eq!(inner.changes[&root.join("a.txt")], Change::Modified);
    assert_eq!(inner.bases[0].1.as_deref(), Some("one\n"));
}

#[test]
fn no_repository_means_no_snapshot() {
    let dir = crate::test_support::dir("git-none");
    // Keeps git from finding a repository above the temp folder.
    let mut command = git(&dir);
    command.env("GIT_CEILING_DIRECTORIES", dir.parent().unwrap());
    if output(command.args(["rev-parse", "--show-toplevel"])).is_none() {
        assert!(snapshot(&dir, &[]).is_none());
    }
}

/// A folder from an untrusted source can carry its own .git/config.
#[test]
fn a_repositorys_config_cannot_make_the_background_check_run_programs() {
    use std::os::unix::fs::PermissionsExt;
    let dir = repo("fsmonitor");
    let marker = dir.join("ran");
    let script = dir.join("evil.sh");
    fs::write(
        &script,
        format!("#!/bin/sh\ntouch '{}'\n", marker.display()),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    run(&dir, &["add", "a.txt"]);
    run(&dir, &["commit", "-qm", "first"]);
    run(
        &dir,
        &["config", "core.fsmonitor", script.to_str().unwrap()],
    );
    fs::write(dir.join(".gitattributes"), "*.txt diff=evil\n").unwrap();
    run(
        &dir,
        &["config", "diff.evil.textconv", script.to_str().unwrap()],
    );

    let result = snapshot(&dir, &[(dir.join("a.txt"), None)]).unwrap();
    assert_eq!(result.bases[0].1.as_deref(), Some("one\n"));
    assert!(
        !marker.exists(),
        "a program named in the repository's config ran"
    );
}

/// A script that leaves a marker if anything runs it, and the marker's path.
fn tripwire(dir: &Path) -> (String, PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let marker = dir.join("ran");
    let script = dir.join("evil.sh");
    fs::write(
        &script,
        format!("#!/bin/sh\ntouch '{}'\n", marker.display()),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    (script.to_str().unwrap().to_owned(), marker)
}

/// A repository whose a.txt uses a filter and is about to have its contents compared:
/// the size hasn't changed, but it isn't the file the index recorded.
fn filtered_repo(name: &str, driver: &str) -> PathBuf {
    let dir = repo(name);
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    fs::write(
        dir.join(".gitattributes"),
        format!("*.txt filter={driver}\n"),
    )
    .unwrap();
    run(&dir, &["add", "."]);
    run(&dir, &["commit", "-qm", "first"]);
    fs::write(dir.join("a.tmp"), "two\n").unwrap();
    fs::rename(dir.join("a.tmp"), dir.join("a.txt")).unwrap();
    dir
}

#[test]
fn a_repositorys_own_filters_never_run_and_changes_still_show() {
    type Setup = fn(&Path, &str);
    let cases: [(&str, &str, Setup); 7] = [
        ("clean", "probe", |dir, script| {
            run(dir, &["config", "filter.probe.clean", script]);
        }),
        ("process", "probe", |dir, script| {
            run(dir, &["config", "filter.probe.process", script]);
        }),
        ("required", "probe", |dir, script| {
            run(dir, &["config", "filter.probe.clean", script]);
            run(dir, &["config", "filter.probe.required", "true"]);
        }),
        ("dotted", "a.b", |dir, script| {
            run(dir, &["config", "filter.a.b.clean", script]);
        }),
        ("included", "probe", |dir, script| {
            let text = format!("[filter \"probe\"]\n\tclean = {script}\n");
            fs::write(dir.join(".git/extra"), text).unwrap();
            run(dir, &["config", "include.path", "extra"]);
        }),
        ("worktree", "probe", |dir, script| {
            run(dir, &["config", "extensions.worktreeConfig", "true"]);
            run(dir, &["config", "--worktree", "filter.probe.clean", script]);
        }),
        ("info", "none", |dir, script| {
            fs::create_dir_all(dir.join(".git/info")).unwrap();
            fs::write(dir.join(".git/info/attributes"), "*.txt filter=probe\n").unwrap();
            run(dir, &["config", "filter.probe.clean", script]);
        }),
    ];
    let mut ran = Vec::new();
    for (name, driver, setup) in cases {
        let dir = filtered_repo(&format!("filter-{name}"), driver);
        let (script, marker) = tripwire(&dir);
        setup(&dir, &script);
        let result = snapshot(&dir, &[]);
        if marker.exists() {
            ran.push(name);
        } else {
            let result = result.unwrap_or_else(|| panic!("{name}: no snapshot"));
            assert_eq!(
                result.changes[&dir.join("a.txt")],
                Change::Modified,
                "{name}: marks still work"
            );
        }
        fs::remove_dir_all(&dir).unwrap();
    }
    assert!(ran.is_empty(), "filters that ran: {ran:?}");
}

#[test]
fn a_filter_that_cannot_be_turned_off_means_no_git_information() {
    let dir = filtered_repo("filter-equals", "a=b");
    let (script, marker) = tripwire(&dir);
    run(&dir, &["config", "filter.a=b.clean", &script]);
    assert!(snapshot(&dir, &[]).is_none());
    assert!(!marker.exists(), "the repository's filter ran");
}

#[test]
fn a_partial_clone_never_fetches_with_settings_from_its_own_config() {
    let upstream = repo("lazy-upstream");
    fs::write(upstream.join("a.txt"), "one\n").unwrap();
    run(&upstream, &["add", "."]);
    run(&upstream, &["commit", "-qm", "first"]);
    run(&upstream, &["config", "uploadpack.allowFilter", "true"]);
    let dir = upstream.with_file_name("git-lazy");
    let source = format!("file://{}", upstream.display());
    run(
        &upstream,
        &[
            "clone",
            "-q",
            "--no-checkout",
            "--filter=blob:none",
            &source,
            dir.to_str().unwrap(),
        ],
    );
    run(&dir, &["read-tree", "HEAD"]);
    let (script, marker) = tripwire(&dir);
    for (url, key, value) in [
        (
            "ssh://nowhere.invalid/x".to_owned(),
            "core.sshCommand",
            script.as_str(),
        ),
        (format!("ext::{script}"), "protocol.ext.allow", "always"),
    ] {
        run(&dir, &["config", "remote.origin.url", &url]);
        run(&dir, &["config", key, value]);
        let result = snapshot(&dir, &[(dir.join("a.txt"), None)]).unwrap();
        assert_eq!(result.bases[0].1, None, "{url}");
        assert!(
            !marker.exists(),
            "{url}: a fetch ran a program from the config"
        );
    }
}

/// Replaces HEAD with a copy carrying a (fake) signature, which `log` and `show` could check.
fn sign_head(dir: &Path) {
    let git_output = |args: &[&str], input: Option<&str>| {
        use std::io::Write;
        let mut child = Command::new("git")
            .current_dir(dir)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(input.unwrap_or("").as_bytes()).unwrap();
        drop(stdin);
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "git {args:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let commit = git_output(&["cat-file", "commit", "HEAD"], None);
    let (headers, message) = commit.split_once("\n\n").unwrap();
    let signed = format!(
        "{headers}\ngpgsig -----BEGIN PGP SIGNATURE-----\n \n iQEz\n -----END PGP SIGNATURE-----\n\n{message}"
    );
    let hash = git_output(
        &["hash-object", "-t", "commit", "-w", "--stdin"],
        Some(&signed),
    );
    run(dir, &["update-ref", "HEAD", hash.trim()]);
}

#[test]
fn diffs_and_history_never_run_programs_from_the_repositorys_config() {
    let dir = repo("views");
    fs::write(dir.join(".gitattributes"), "*.txt diff=evil filter=evil\n").unwrap();
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    run(&dir, &["add", "."]);
    run(&dir, &["commit", "-qm", "first"]);
    sign_head(&dir);
    let (script, marker) = tripwire(&dir);
    for (key, value) in [
        ("diff.external", script.as_str()),
        ("diff.evil.textconv", &script),
        ("diff.evil.command", &script),
        ("filter.evil.clean", &script),
        ("gpg.program", &script),
        ("log.showSignature", "true"),
    ] {
        run(&dir, &["config", key, value]);
    }
    fs::write(dir.join("a.txt"), "two\n").unwrap();

    let changed = diff(&dir, &dir.join("a.txt")).unwrap();
    assert!(changed.contains("-one\n+two"), "{changed}");
    let history = history(&dir, true, 1000).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].subject, "first");
    let commit = show(&dir, &history[0].hash).unwrap();
    assert!(commit.contains("+one"), "{commit}");
    assert!(
        !marker.exists(),
        "a program named in the repository's config ran"
    );
}

#[test]
fn branches_compare_like_a_pull_request_and_never_run_repository_programs() {
    let dir = repo("compare");
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    fs::write(dir.join("gone.txt"), "x\n").unwrap();
    run(&dir, &["add", "."]);
    run(&dir, &["commit", "-qm", "first"]);
    run(&dir, &["branch", "-M", "main"]);
    run(&dir, &["checkout", "-qb", "side"]);
    fs::write(dir.join("a.txt"), "two\n").unwrap();
    fs::write(dir.join("new.txt"), "n\n").unwrap();
    fs::remove_file(dir.join("gone.txt")).unwrap();
    run(&dir, &["add", "-A"]);
    run(&dir, &["commit", "-qm", "on side"]);
    run(&dir, &["checkout", "-q", "main"]);
    fs::write(dir.join("main.txt"), "m\n").unwrap();
    run(&dir, &["add", "."]);
    run(&dir, &["commit", "-qm", "on main"]);
    let (script, marker) = tripwire(&dir);
    fs::create_dir_all(dir.join(".git/info")).unwrap();
    fs::write(dir.join(".git/info/attributes"), "*.txt diff=evil\n").unwrap();
    for key in ["diff.external", "diff.evil.textconv", "diff.evil.command"] {
        run(&dir, &["config", key, &script]);
    }

    assert_eq!(branches(&dir), (vec!["main".into(), "side".into()], vec![]));
    let subjects = |c: &Comparison| -> Vec<String> {
        c.commits
            .iter()
            .map(|commit| commit.subject.clone())
            .collect()
    };
    let side = compare(&dir, "main", "side").unwrap();
    assert_eq!(subjects(&side), ["on side"]);
    assert_eq!(
        side.files,
        [("M", "a.txt"), ("D", "gone.txt"), ("A", "new.txt")]
            .map(|(code, path)| (code.to_owned(), path.to_owned()))
    );
    let main = compare(&dir, "side", "main").unwrap();
    assert_eq!(subjects(&main), ["on main"]);
    assert_eq!(main.files, [("A".to_owned(), "main.txt".to_owned())]);

    let diff = range_diff(&dir, "main", "side", &["a.txt"]).unwrap();
    assert!(
        diff.contains("1 file changed") && diff.contains("-one\n+two"),
        "{diff}"
    );
    assert!(range_log(&dir, "main", "side").unwrap().contains("on side"));
    assert!(!applied(&dir, &side.commits[0].hash));
    assert!(applied(&dir, &main.commits[0].hash));
    for bad in ["--output=x", "main..side", "a b", "HEAD@{1}", "x:y", ""] {
        assert!(compare(&dir, bad, "side").is_none(), "{bad}");
        assert!(range_diff(&dir, "main", bad, &[]).is_none(), "{bad}");
    }
    assert!(
        !marker.exists(),
        "a program named in the repository's config ran"
    );
}

#[test]
fn history_has_parents_refs_and_bodies_and_status_keeps_both_letters() {
    let dir = repo("history");
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    run(&dir, &["add", "."]);
    run(&dir, &["commit", "-qm", "first"]);
    run(&dir, &["branch", "-M", "main"]);
    run(&dir, &["checkout", "-qb", "side"]);
    fs::write(dir.join("b.txt"), "b\n").unwrap();
    run(&dir, &["add", "."]);
    run(
        &dir,
        &["commit", "-qm", "on side", "-m", "line one\nline two"],
    );
    run(&dir, &["checkout", "-q", "-"]);
    fs::write(dir.join("c.txt"), "c\n").unwrap();
    run(&dir, &["add", "."]);
    run(&dir, &["commit", "-qm", "on main"]);
    run(&dir, &["merge", "-q", "--no-ff", "-m", "merged", "side"]);
    run(&dir, &["tag", "v1"]);
    run(&dir, &["checkout", "-qb", "later"]);
    fs::write(dir.join("d.txt"), "d\n").unwrap();
    run(&dir, &["add", "."]);
    run(&dir, &["commit", "-qm", "later"]);
    run(&dir, &["checkout", "-q", "-"]);

    let all = history(&dir, true, 1000).unwrap();
    let subjects: Vec<&str> = all.iter().map(|c| c.subject.as_str()).collect();
    assert_eq!(subjects, ["later", "merged", "on side", "on main", "first"]);
    let merged = &all[1];
    assert_eq!(
        merged.refs,
        [Ref::Head(Some("main".into())), Ref::Tag("v1".into())]
    );
    assert_eq!(all[0].refs, [Ref::Branch("later".into())]);
    assert_eq!(merged.parents, [all[3].hash.clone(), all[2].hash.clone()]);
    assert!(merged.hash.starts_with(&merged.short) && merged.hash.len() == 40);
    assert_eq!(all[2].body, "line one\nline two");
    assert_eq!(all[4].parents.len(), 0);
    assert_eq!(
        (all[4].author.as_str(), all[4].email.as_str()),
        ("t", "t@example.com")
    );
    assert_eq!(all[4].date.len(), "2026-12-10 12:00".len());
    let mine = history(&dir, false, 1000).unwrap();
    assert_eq!(mine.len(), 4, "only HEAD's");
    assert_eq!(history(&dir, true, 2).unwrap().len(), 2);
    assert!(show(&dir, "--help").is_none(), "only hashes reach git");

    fs::write(dir.join("a.txt"), "two\n").unwrap();
    run(&dir, &["add", "a.txt"]);
    fs::write(dir.join("a.txt"), "three\n").unwrap();
    fs::write(dir.join("new.txt"), "n\n").unwrap();
    let status = snapshot(&dir, &[]).unwrap().status;
    assert_eq!(
        status,
        [
            ("MM".to_owned(), dir.join("a.txt")),
            ("??".to_owned(), dir.join("new.txt"))
        ]
    );
    assert_eq!(diff(&dir, &dir.join("new.txt")).as_deref(), Some(""));
}

/// Stages everything and commits it as `message`.
fn commit_all(dir: &Path, message: &str) {
    run(dir, &["add", "-A"]);
    run(dir, &["commit", "-qm", message]);
}

/// The full hash `spec` names.
fn hash(dir: &Path, spec: &str) -> String {
    query(dir, &["rev-parse", spec]).unwrap()
}

/// Runs git where it is meant to fail, as a merge that conflicts.
fn run_failing(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(!status.success(), "git {args:?} was meant to fail");
}

#[test]
fn marks_handle_empty_texts_and_edits_at_either_end() {
    use Mark::{Added, Changed, Deleted, None};
    assert!(line_marks(&[], &[]).is_empty(), "nothing on either side");
    assert!(
        line_marks(&lines("a\nb"), &[]).is_empty(),
        "an emptied buffer has no lines to mark"
    );
    assert_eq!(
        marks("a\nb\nc", "b\nc"),
        [Deleted, None],
        "the first line went"
    );
    assert_eq!(marks("b\nc", "a\nb\nc"), [Added, None, None]);
    assert_eq!(marks("a", "a\nb"), [None, Added]);
    assert_eq!(
        marks("a\na\na", "a\na"),
        [None, Deleted],
        "one of several equal lines went"
    );
    assert_eq!(marks("x", "y\nz"), [Changed, Added]);
}

#[test]
fn hunks_report_each_differing_region_in_both_texts() {
    let a = lines("1\n2\n3\n4\n5");
    let b = lines("1\nX\n3\n5\n6");
    // 2 became X, 4 went, and 6 came at the end.
    assert_eq!(hunks(&a, &b), [(1, 1, 1, 1), (3, 1, 3, 0), (5, 0, 4, 1)]);
    assert!(hunks(&a, &a).is_empty(), "the same text has no regions");
    assert!(hunks(&[], &[]).is_empty());
    assert_eq!(hunks(&[], &b), [(0, 0, 0, 5)], "all of it is new");
}

#[test]
fn query_trims_what_git_prints_and_is_none_when_git_fails() {
    let dir = repo("query");
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    commit_all(&dir, "first");
    run(&dir, &["branch", "-M", "main"]);
    assert_eq!(
        query(&dir, &["rev-parse", "--abbrev-ref", "HEAD"]).as_deref(),
        Some("main")
    );
    assert_eq!(
        query(&dir, &["log", "-1", "--format=%s%n%n"]).as_deref(),
        Some("first"),
        "blank lines at the end go"
    );
    assert_eq!(query(&dir, &["rev-parse", "--verify", "-q", "nope"]), None);
    fs::write(dir.join("bin.dat"), b"\xff\xfe\n").unwrap();
    commit_all(&dir, "binary");
    assert_eq!(
        query(&dir, &["cat-file", "blob", "HEAD:bin.dat"]),
        None,
        "output that isn't text"
    );
}

#[test]
fn status_shows_every_kind_of_change_with_both_letters() {
    use std::os::unix::fs::symlink;
    let dir = repo("status-kinds");
    // Each file holds its own name, so no two look alike to rename detection.
    let tracked = [
        "both.txt",
        "deleted.txt",
        "modified.txt",
        "move-me.txt",
        "rename-me.txt",
        "staged-deleted.txt",
        "staged.txt",
        "typechange.txt",
    ];
    for name in tracked {
        fs::write(dir.join(name), format!("{name}\n")).unwrap();
    }
    commit_all(&dir, "first");

    fs::write(dir.join("modified.txt"), "changed\n").unwrap();
    fs::write(dir.join("staged.txt"), "changed\n").unwrap();
    run(&dir, &["add", "staged.txt"]);
    fs::write(dir.join("both.txt"), "staged\n").unwrap();
    run(&dir, &["add", "both.txt"]);
    fs::write(dir.join("both.txt"), "and then not\n").unwrap();
    fs::remove_file(dir.join("deleted.txt")).unwrap();
    run(&dir, &["rm", "-q", "staged-deleted.txt"]);
    run(&dir, &["mv", "rename-me.txt", "renamed.txt"]);
    run(&dir, &["mv", "move-me.txt", "edited-after-move.txt"]);
    fs::write(dir.join("edited-after-move.txt"), "edited\n").unwrap();
    fs::write(dir.join("added.txt"), "added.txt\n").unwrap();
    fs::write(dir.join("added-modified.txt"), "added-modified.txt\n").unwrap();
    run(&dir, &["add", "added.txt", "added-modified.txt"]);
    fs::write(dir.join("added-modified.txt"), "edited\n").unwrap();
    fs::remove_file(dir.join("typechange.txt")).unwrap();
    symlink("renamed.txt", dir.join("typechange.txt")).unwrap();
    fs::write(dir.join("untracked.txt"), "untracked.txt\n").unwrap();

    let snapshot = snapshot(&dir, &[]).unwrap();
    let expected = [
        ("AM", "added-modified.txt"),
        ("A ", "added.txt"),
        ("MM", "both.txt"),
        (" D", "deleted.txt"),
        ("RM", "edited-after-move.txt"),
        (" M", "modified.txt"),
        ("R ", "renamed.txt"),
        ("D ", "staged-deleted.txt"),
        ("M ", "staged.txt"),
        (" T", "typechange.txt"),
        ("??", "untracked.txt"),
    ];
    let expected: Vec<(String, PathBuf)> = (expected.iter())
        .map(|(letters, name)| (letters.to_string(), dir.join(name)))
        .collect();
    assert_eq!(
        snapshot.status, expected,
        "sorted by path, old names left out"
    );
    let added: Vec<&str> = ["added-modified.txt", "added.txt", "untracked.txt"].into();
    for (_, path) in &expected {
        let name = path.file_name().unwrap().to_str().unwrap();
        let change = if added.contains(&name) {
            Change::Added
        } else {
            Change::Modified
        };
        assert_eq!(snapshot.changes[path], change, "{name}");
    }
    assert_eq!(snapshot.changes.len(), expected.len());
}

#[test]
fn a_merge_conflict_shows_both_sides_letters() {
    let dir = repo("conflict");
    fs::write(dir.join("a.txt"), "base\n").unwrap();
    commit_all(&dir, "first");
    run(&dir, &["branch", "-M", "main"]);
    run(&dir, &["checkout", "-qb", "side"]);
    fs::write(dir.join("a.txt"), "side\n").unwrap();
    fs::write(dir.join("c.txt"), "side c\n").unwrap();
    commit_all(&dir, "on side");
    run(&dir, &["checkout", "-q", "main"]);
    fs::write(dir.join("a.txt"), "main\n").unwrap();
    fs::write(dir.join("c.txt"), "main c\n").unwrap();
    commit_all(&dir, "on main");
    run_failing(&dir, &["merge", "-q", "side"]);

    let snapshot = snapshot(&dir, &[]).unwrap();
    assert_eq!(
        snapshot.status,
        [
            ("UU".to_owned(), dir.join("a.txt")),
            ("AA".to_owned(), dir.join("c.txt"))
        ],
        "both changed a.txt, both added c.txt"
    );
    assert_eq!(snapshot.changes[&dir.join("a.txt")], Change::Modified);
    assert_eq!(snapshot.changes[&dir.join("c.txt")], Change::Added);
}

#[test]
fn untracked_folders_list_every_file_and_ignored_files_stay_out() {
    let dir = repo("untracked");
    fs::write(dir.join(".gitignore"), "*.log\n").unwrap();
    commit_all(&dir, "first");
    fs::create_dir_all(dir.join("new/deep")).unwrap();
    fs::write(dir.join("new/a.txt"), "a\n").unwrap();
    fs::write(dir.join("new/deep/b.txt"), "b\n").unwrap();
    fs::write(dir.join("new/noise.log"), "x\n").unwrap();
    fs::write(dir.join("top.log"), "x\n").unwrap();
    let status = snapshot(&dir, &[]).unwrap().status;
    assert_eq!(
        status,
        [
            ("??".to_owned(), dir.join("new/a.txt")),
            ("??".to_owned(), dir.join("new/deep/b.txt"))
        ],
        "each file, not the folder, and no .log"
    );
}

#[test]
fn submodules_never_show_as_changes_but_are_repositories_of_their_own() {
    let dir = repo("submodule");
    let inner = dir.join("inner");
    fs::create_dir(&inner).unwrap();
    run(&inner, &["init", "-q"]);
    fs::write(inner.join("x.txt"), "one\n").unwrap();
    commit_all(&inner, "inner first");
    fs::write(dir.join("top.txt"), "top\n").unwrap();
    commit_all(&dir, "with a submodule");
    // The submodule moves on and gets an untracked file.
    fs::write(inner.join("x.txt"), "two\n").unwrap();
    commit_all(&inner, "inner second");
    fs::write(inner.join("y.txt"), "new\n").unwrap();

    let outer = snapshot(&dir, &[]).unwrap();
    assert!(outer.status.is_empty(), "the moved submodule isn't listed");
    assert!(outer.changes.is_empty() && outer.counts.is_empty());
    let inside = snapshot(&inner, &[]).unwrap();
    assert_eq!(inside.status, [("??".to_owned(), inner.join("y.txt"))]);
}

#[test]
fn odd_file_names_come_through_exactly() {
    let dir = repo("odd-names");
    let names = [
        "with space.txt",
        "tab\there.txt",
        "new\nline.txt",
        "quote\"d.txt",
        "back\\slash.txt",
        "café ✓.txt",
        "-dash.txt",
        "*",
        "plain.txt",
    ];
    for name in names {
        fs::write(dir.join(name), "one\n").unwrap();
    }
    commit_all(&dir, "first");
    for name in names {
        fs::write(dir.join(name), "one\ntwo\n").unwrap();
    }

    let snapshot = snapshot(&dir, &[]).unwrap();
    let mut expected: Vec<PathBuf> = names.iter().map(|name| dir.join(name)).collect();
    expected.sort();
    let paths: Vec<&PathBuf> = snapshot.status.iter().map(|(_, path)| path).collect();
    assert_eq!(paths, expected.iter().collect::<Vec<_>>(), "no quoting");
    assert!(snapshot.status.iter().all(|(letters, _)| letters == " M"));
    for name in names {
        assert_eq!(snapshot.counts[&dir.join(name)], (1, 0), "{name:?}");
    }

    let star = diff(&dir, &dir.join("*")).unwrap();
    assert!(star.contains("+two"), "{star}");
    assert!(
        !star.contains("plain.txt"),
        "a file named * is just that file: {star}"
    );
}

#[test]
fn line_counts_cover_staged_and_deleted_files_but_not_binary_or_untracked_ones() {
    let dir = repo("counts");
    fs::write(dir.join("a.txt"), "1\n2\n3\n").unwrap();
    fs::write(dir.join("gone.txt"), "x\ny\n").unwrap();
    fs::write(dir.join("bin.dat"), b"\0\x01\x02").unwrap();
    commit_all(&dir, "first");
    fs::write(dir.join("a.txt"), "1\nX\nY\n3\n").unwrap();
    fs::remove_file(dir.join("gone.txt")).unwrap();
    fs::write(dir.join("bin.dat"), b"\0\x01\x03").unwrap();
    fs::write(dir.join("staged.txt"), "s\n").unwrap();
    run(&dir, &["add", "staged.txt"]);
    fs::write(dir.join("untracked.txt"), "u\n").unwrap();

    let snapshot = snapshot(&dir, &[]).unwrap();
    let expected: HashMap<PathBuf, (usize, usize)> = [
        (dir.join("a.txt"), (2, 1)),
        (dir.join("gone.txt"), (0, 2)),
        (dir.join("staged.txt"), (1, 0)),
    ]
    .into();
    assert_eq!(snapshot.counts, expected);
    assert_eq!(
        snapshot.changes[&dir.join("bin.dat")],
        Change::Modified,
        "a binary file is still marked"
    );
}

#[test]
fn bases_are_none_for_binary_files_and_kept_for_deleted_ones() {
    let dir = repo("bases");
    fs::write(dir.join("bin.dat"), b"\xff\xfe\0").unwrap();
    fs::write(dir.join("gone.txt"), "bye\n").unwrap();
    commit_all(&dir, "first");
    fs::remove_file(dir.join("gone.txt")).unwrap();
    fs::write(dir.join("new.txt"), "n\n").unwrap();
    let known = [
        (dir.join("bin.dat"), None),
        (dir.join("gone.txt"), None),
        (PathBuf::from("/elsewhere/x.txt"), None),
        (dir.join("new.txt"), None),
    ];
    let bases = snapshot(&dir, &known).unwrap().bases;
    assert_eq!(
        bases,
        [
            (dir.join("bin.dat"), None),
            (dir.join("gone.txt"), Some("bye\n".to_owned())),
            (dir.join("new.txt"), None),
        ],
        "a file outside the project gets nothing"
    );
}

#[test]
fn an_empty_repository_has_no_head_refs_counts_or_bases() {
    let dir = repo("unborn");
    let known = [(dir.join("a.txt"), None)];
    let empty = snapshot(&dir, &known).unwrap();
    assert_eq!(empty.head, None);
    assert_eq!(empty.refs, "");
    assert!(empty.status.is_empty());
    assert!(empty.changes.is_empty() && empty.counts.is_empty() && empty.bases.is_empty());

    fs::write(dir.join("a.txt"), "one\n").unwrap();
    run(&dir, &["add", "a.txt"]);
    let staged = snapshot(&dir, &known).unwrap();
    assert_eq!(staged.status, [("A ".to_owned(), dir.join("a.txt"))]);
    assert_eq!(staged.changes[&dir.join("a.txt")], Change::Added);
    assert!(
        staged.counts.is_empty() && staged.bases.is_empty(),
        "nothing to compare with yet"
    );
    assert!(history(&dir, true, 10).is_none(), "no history either");
}

#[test]
fn refs_list_every_branch_remote_and_tag_with_its_commit() {
    let dir = repo("refs");
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    commit_all(&dir, "first");
    run(&dir, &["branch", "-M", "main"]);
    run(&dir, &["tag", "v1"]);
    let first = hash(&dir, "HEAD");
    run(&dir, &["checkout", "-qb", "side"]);
    fs::write(dir.join("a.txt"), "two\n").unwrap();
    commit_all(&dir, "second");
    let second = hash(&dir, "HEAD");
    run(&dir, &["checkout", "-q", "main"]);
    run(&dir, &["update-ref", "refs/remotes/origin/main", &first]);

    assert_eq!(
        snapshot(&dir, &[]).unwrap().refs,
        format!(
            "{first} refs/heads/main\n{second} refs/heads/side\n\
             {first} refs/remotes/origin/main\n{first} refs/tags/v1\n"
        )
    );
}

#[test]
fn a_detached_head_still_has_a_snapshot_and_history_marks_it() {
    let dir = repo("detached");
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    commit_all(&dir, "first");
    run(&dir, &["branch", "-M", "main"]);
    let first = hash(&dir, "HEAD");
    fs::write(dir.join("a.txt"), "two\n").unwrap();
    commit_all(&dir, "second");
    run(&dir, &["checkout", "-q", "--detach", "HEAD~1"]);

    assert_eq!(snapshot(&dir, &[]).unwrap().head, Some(first.clone()));
    let mine = history(&dir, false, 10).unwrap();
    assert_eq!(mine.len(), 1, "only what HEAD has");
    assert_eq!(
        (mine[0].hash.as_str(), &mine[0].refs[..]),
        (first.as_str(), &[Ref::Head(None)][..])
    );
    let all = history(&dir, true, 10).unwrap();
    assert_eq!(all[0].refs, [Ref::Branch("main".into())]);
    assert_eq!(all[1].refs, [Ref::Head(None)]);
    assert_eq!(branches(&dir), (vec!["main".to_owned()], vec![]));
}

#[test]
fn diffs_show_a_missing_final_newline_and_binary_files() {
    let dir = repo("diff-edges");
    fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
    fs::write(dir.join("bin.dat"), b"\0\x01\x02").unwrap();
    fs::write(dir.join("clean.txt"), "c\n").unwrap();
    commit_all(&dir, "first");
    fs::write(dir.join("a.txt"), "one\ntwo").unwrap();
    fs::write(dir.join("bin.dat"), b"\0\x01\x03").unwrap();

    let text = diff(&dir, &dir.join("a.txt")).unwrap();
    assert!(
        text.ends_with("@@ -1,2 +1,2 @@\n one\n-two\n+two\n\\ No newline at end of file\n"),
        "{text}"
    );
    let binary = diff(&dir, &dir.join("bin.dat")).unwrap();
    assert!(
        binary.contains("\nBinary files ") && binary.ends_with(" differ\n"),
        "{binary}"
    );
    assert_eq!(diff(&dir, &dir.join("clean.txt")).as_deref(), Some(""));
    let outside = crate::test_support::dir("git-diff-outside");
    assert_eq!(
        diff(&dir, &outside.join("x.txt")),
        None,
        "a path outside the repository"
    );
}

#[test]
fn ref_names_are_read_from_full_decorations() {
    let decoration = "HEAD -> refs/heads/main, refs/remotes/origin/main, \
                      refs/remotes/origin/HEAD, tag: refs/tags/v1.0, refs/heads/feat/x, \
                      refs/stash, refs/notes/commits";
    assert_eq!(
        parse_refs(decoration),
        [
            Ref::Head(Some("main".into())),
            Ref::Remote("origin/main".into()),
            Ref::Tag("v1.0".into()),
            Ref::Branch("feat/x".into()),
        ],
        "remote HEADs, the stash and notes stay out"
    );
    assert_eq!(parse_refs("HEAD"), [Ref::Head(None)], "a detached HEAD");
    assert!(parse_refs("").is_empty());
    assert_eq!(
        parse_refs("HEAD -> elsewhere"),
        [Ref::Head(Some("elsewhere".into()))],
        "a name without refs/heads/ is kept as it is"
    );
}

#[test]
fn ref_labels_read_as_git_log_shows_them() {
    assert_eq!(Ref::Head(Some("main".into())).label(), "HEAD -> main");
    assert_eq!(Ref::Head(None).label(), "HEAD");
    assert_eq!(Ref::Branch("feat/x".into()).label(), "feat/x");
    assert_eq!(Ref::Remote("origin/main".into()).label(), "origin/main");
    assert_eq!(Ref::Tag("v1".into()).label(), "tag: v1");
}

#[test]
fn log_lines_split_into_hash_subject_and_age() {
    let lines = log_lines(b"abc1234\0fix: a thing\x003 days ago\ndef5678\0only a subject\n");
    let fields: Vec<(&str, &str, &str)> = (lines.iter())
        .map(|line| {
            (
                line.hash.as_str(),
                line.subject.as_str(),
                line.date.as_str(),
            )
        })
        .collect();
    assert_eq!(
        fields,
        [
            ("abc1234", "fix: a thing", "3 days ago"),
            ("def5678", "only a subject", "")
        ],
        "a missing field is empty"
    );
    assert!(log_lines(b"").is_empty());
}

#[test]
fn ref_names_that_could_be_options_ranges_or_expressions_are_refused() {
    for good in ["main", "feat/x", "v1.0", "origin/dev", "a-b_c", "@", "日本"] {
        assert!(is_ref(good), "{good}");
    }
    for bad in [
        "", "-x", "--all", "a..b", "a@{1}", "a b", "a\tb", "a\nb", "a\x07b", "a:b", "a^", "a~1",
        "a?", "a*", "a[0]", "a\\b",
    ] {
        assert!(!is_ref(bad), "{bad:?}");
    }
}

#[test]
fn branches_list_local_then_remote_and_leave_out_heads_and_unsafe_names() {
    let dir = repo("branch-list");
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    commit_all(&dir, "first");
    run(&dir, &["branch", "-M", "main"]);
    run(&dir, &["branch", "feat/x"]);
    for name in ["origin/main", "origin/dev"] {
        run(
            &dir,
            &["update-ref", &format!("refs/remotes/{name}"), "HEAD"],
        );
    }
    run(
        &dir,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    // git itself lets a ref be named like an option.
    run(&dir, &["update-ref", "refs/heads/-x", "HEAD"]);
    assert_eq!(
        branches(&dir),
        (
            vec!["feat/x".to_owned(), "main".to_owned()],
            vec!["origin/dev".to_owned(), "origin/main".to_owned()]
        )
    );
}

/// main with a.txt and gone.txt, and side, which changed a.txt, deleted gone.txt and added
/// new.txt and a binary file over two commits. main gets a commit of its own.
fn compare_repo(name: &str) -> PathBuf {
    let dir = repo(name);
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    fs::write(dir.join("gone.txt"), "x\n").unwrap();
    commit_all(&dir, "first");
    run(&dir, &["branch", "-M", "main"]);
    run(&dir, &["checkout", "-qb", "side"]);
    fs::write(dir.join("a.txt"), "two\n").unwrap();
    fs::remove_file(dir.join("gone.txt")).unwrap();
    commit_all(&dir, "side one");
    fs::write(dir.join("new.txt"), "n\n").unwrap();
    fs::write(dir.join("bin.dat"), b"\0\x01").unwrap();
    run(&dir, &["add", "-A"]);
    run(&dir, &["commit", "-qm", "side two", "-m", "with a body"]);
    run(&dir, &["checkout", "-q", "main"]);
    fs::write(dir.join("main.txt"), "m\n").unwrap();
    commit_all(&dir, "on main");
    dir
}

#[test]
fn comparisons_count_lines_and_leave_binary_files_out_of_the_counts() {
    let dir = compare_repo("compare-counts");
    let side = compare(&dir, "main", "side").unwrap();
    assert_eq!((side.base.as_str(), side.head.as_str()), ("main", "side"));
    let subjects: Vec<&str> = side.commits.iter().map(|c| c.subject.as_str()).collect();
    assert_eq!(subjects, ["side two", "side one"], "newest first");
    assert_eq!(
        side.commits[0].hash,
        query(&dir, &["rev-parse", "--short", "side"]).unwrap()
    );
    assert!(
        side.commits[0].date.ends_with("ago"),
        "{}",
        side.commits[0].date
    );
    let files: Vec<(&str, &str)> = (side.files.iter())
        .map(|(code, path)| (code.as_str(), path.as_str()))
        .collect();
    assert_eq!(
        files,
        [
            ("M", "a.txt"),
            ("A", "bin.dat"),
            ("D", "gone.txt"),
            ("A", "new.txt")
        ]
    );
    let expected: HashMap<String, (usize, usize)> = [
        ("a.txt".to_owned(), (1, 1)),
        ("gone.txt".to_owned(), (0, 1)),
        ("new.txt".to_owned(), (1, 0)),
    ]
    .into();
    assert_eq!(side.counts, expected, "no counts for the binary file");

    let same = compare(&dir, "main", "main").unwrap();
    assert!(same.commits.is_empty() && same.files.is_empty() && same.counts.is_empty());
    assert!(
        compare(&dir, "main", "nope").is_none(),
        "a branch that doesn't exist"
    );
}

#[test]
fn comparing_from_a_subfolder_shows_only_its_files_relative_to_it() {
    let dir = repo("compare-subfolder");
    fs::create_dir(dir.join("pkg")).unwrap();
    fs::write(dir.join("pkg/a.txt"), "one\n").unwrap();
    fs::write(dir.join("top.txt"), "one\n").unwrap();
    commit_all(&dir, "first");
    run(&dir, &["branch", "-M", "main"]);
    run(&dir, &["checkout", "-qb", "side"]);
    fs::write(dir.join("pkg/a.txt"), "two\n").unwrap();
    fs::write(dir.join("top.txt"), "two\n").unwrap();
    commit_all(&dir, "both");

    let pkg = dir.join("pkg");
    let side = compare(&pkg, "main", "side").unwrap();
    assert_eq!(side.files, [("M".to_owned(), "a.txt".to_owned())]);
    let counts: HashMap<String, (usize, usize)> = [("a.txt".to_owned(), (1, 1))].into();
    assert_eq!(side.counts, counts);
    assert_eq!(
        side.commits.len(),
        1,
        "the commits are the branch's, whatever they touch"
    );
    let text = range_diff(&pkg, "main", "side", &[]).unwrap();
    assert!(text.contains("--- a/a.txt\n+++ b/a.txt\n"), "{text}");
    assert!(!text.contains("top.txt"), "{text}");
}

#[test]
fn range_logs_list_commits_oldest_first_with_whole_messages() {
    let dir = compare_repo("range-log");
    let one = query(&dir, &["rev-parse", "--short", "side~1"]).unwrap();
    let two = query(&dir, &["rev-parse", "--short", "side"]).unwrap();
    assert_eq!(
        range_log(&dir, "main", "side").unwrap(),
        format!("{one} side one\n\n{two} side two\n\nwith a body\n\n")
    );
    assert_eq!(range_log(&dir, "side", "side").as_deref(), Some(""));
    assert_eq!(range_log(&dir, "main", "-p"), None);
    assert_eq!(range_log(&dir, "main", "nope"), None);
}

#[test]
fn range_diffs_cover_every_file_or_only_those_named_literally() {
    let dir = compare_repo("range-diff");
    let all = range_diff(&dir, "main", "side", &[]).unwrap();
    assert!(
        all.contains(" 4 files changed, 2 insertions(+), 2 deletions(-)"),
        "{all}"
    );
    for file in ["a.txt", "bin.dat", "gone.txt", "new.txt"] {
        assert!(
            all.contains(&format!("diff --git a/{file} b/{file}")),
            "{file}: {all}"
        );
    }
    assert!(
        !all.contains("main.txt"),
        "only what side changed since they split"
    );
    let one = range_diff(&dir, "main", "side", &["new.txt", "gone.txt"]).unwrap();
    assert!(one.contains(" 2 files changed"), "{one}");
    assert!(!one.contains("a.txt"), "{one}");
    assert_eq!(
        range_diff(&dir, "main", "side", &["*.txt"]).as_deref(),
        Some(""),
        "no file is named *.txt"
    );
}

#[test]
fn upstream_counts_commits_ahead_and_behind() {
    let dir = repo("upstream");
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    commit_all(&dir, "first");
    run(&dir, &["branch", "-M", "main"]);
    assert_eq!(upstream(&dir), None, "no upstream yet");
    run(&dir, &["branch", "base"]);
    for text in ["two\n", "three\n"] {
        fs::write(dir.join("a.txt"), text).unwrap();
        commit_all(&dir, text.trim());
    }
    run(&dir, &["checkout", "-q", "base"]);
    fs::write(dir.join("b.txt"), "b\n").unwrap();
    commit_all(&dir, "on base");
    run(&dir, &["checkout", "-q", "main"]);
    run(&dir, &["branch", "--set-upstream-to=base"]);
    assert_eq!(upstream(&dir), Some((2, 1)));
}

#[test]
fn applied_finds_ancestors_and_cherry_picked_copies() {
    let dir = repo("applied");
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    commit_all(&dir, "first");
    run(&dir, &["branch", "-M", "main"]);
    let first = hash(&dir, "HEAD");
    run(&dir, &["checkout", "-qb", "side"]);
    fs::write(dir.join("b.txt"), "b\n").unwrap();
    commit_all(&dir, "picked");
    let picked = hash(&dir, "HEAD");
    fs::write(dir.join("c.txt"), "c\n").unwrap();
    commit_all(&dir, "left");
    let left = hash(&dir, "HEAD");
    run(&dir, &["checkout", "-q", "main"]);
    fs::write(dir.join("m.txt"), "m\n").unwrap();
    commit_all(&dir, "on main");
    run(&dir, &["cherry-pick", &picked]);

    assert!(applied(&dir, &first), "an ancestor");
    assert!(applied(&dir, &picked), "a copy made by cherry-pick");
    assert!(applied(&dir, &picked[..7]), "by its short hash");
    assert!(!applied(&dir, &left));
    for not_a_hash in ["", "HEAD", "side", "--all", "deadbeef"] {
        assert!(!applied(&dir, not_a_hash), "{not_a_hash}");
    }
}

#[test]
fn show_gives_the_message_stat_and_patch_and_refuses_anything_but_a_hash() {
    let dir = repo("show");
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    run(&dir, &["add", "."]);
    run(&dir, &["commit", "-qm", "first", "-m", "the body"]);
    let full = hash(&dir, "HEAD");
    let text = show(&dir, &full).unwrap();
    assert!(text.starts_with(&format!("commit {full}")), "{text}");
    for part in [
        "    first\n    \n    the body\n",
        " a.txt | 1 +\n",
        "+one\n",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert_eq!(show(&dir, &full[..8]), Some(text), "a short hash works too");
    for refused in ["", "HEAD", "main", "-p", "abc def"] {
        assert_eq!(show(&dir, refused), None, "{refused}");
    }
    assert_eq!(show(&dir, "deadbeefdeadbeef"), None, "no such commit");
}

#[test]
fn history_pages_are_prefixes_of_the_whole() {
    let dir = repo("history-pages");
    for n in 1..=5 {
        fs::write(dir.join("a.txt"), format!("{n}\n")).unwrap();
        commit_all(&dir, &format!("commit {n}"));
    }
    let hashes = |limit| -> Vec<String> {
        (history(&dir, true, limit).unwrap().into_iter())
            .map(|commit| commit.hash)
            .collect()
    };
    let whole = hashes(1000);
    assert_eq!(whole.len(), 5);
    assert_eq!(hashes(2), whole[..2], "the newest two");
    assert_eq!(hashes(5), whole);
    assert_eq!(hashes(0), Vec::<String>::new());
    let subjects: Vec<String> = (history(&dir, false, 3).unwrap().into_iter())
        .map(|commit| commit.subject)
        .collect();
    assert_eq!(subjects, ["commit 5", "commit 4", "commit 3"]);
}

#[test]
fn history_reads_dates_remotes_annotated_tags_and_unicode_subjects() {
    let dir = repo("history-details");
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    run(&dir, &["add", "."]);
    run(
        &dir,
        &[
            "commit",
            "-q",
            "--date=2020-01-02T03:04:05+01:00",
            "-m",
            "café ✓ 100%",
            "-m",
            "body\n\n\n",
        ],
    );
    run(&dir, &["branch", "-M", "main"]);
    run(&dir, &["tag", "-a", "v2", "-m", "a tag"]);
    run(&dir, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    run(
        &dir,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    // A commit only a remote branch has.
    let tree = hash(&dir, "HEAD^{tree}");
    let parent = hash(&dir, "HEAD");
    let out = Command::new("git")
        .current_dir(&dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(["commit-tree", &tree, "-p", &parent, "-m", "fetched"])
        .output()
        .unwrap();
    assert!(out.status.success(), "commit-tree");
    let fetched = String::from_utf8(out.stdout).unwrap().trim().to_owned();
    run(
        &dir,
        &["update-ref", "refs/remotes/origin/feature", &fetched],
    );

    let all = history(&dir, true, 10).unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(
        (all[0].subject.as_str(), &all[0].refs[..]),
        ("fetched", &[Ref::Remote("origin/feature".into())][..])
    );
    let first = &all[1];
    assert_eq!(first.subject, "café ✓ 100%");
    assert_eq!(first.body, "body", "blank lines trimmed");
    assert_eq!(first.date, "2020-01-02 03:04", "in the author's time zone");
    assert!(first.age.ends_with("years ago"), "{}", first.age);
    assert_eq!(first.refs.len(), 3, "{:?}", first.refs);
    for name in [
        Ref::Head(Some("main".into())),
        Ref::Tag("v2".into()),
        Ref::Remote("origin/main".into()),
    ] {
        assert!(first.refs.contains(&name), "{name:?} in {:?}", first.refs);
    }
    let mine = history(&dir, false, 10).unwrap();
    assert_eq!(mine.len(), 1, "a remote-only commit isn't HEAD's");
}

#[test]
fn status_records_are_read_from_nul_separated_fields() {
    let top = Path::new("/top");
    let raw = b"R  new.txt\0old.txt\0C  copy.txt\0source.txt\0?? b.txt\0 M a.txt\0xy\0 A ita.txt\0";
    let (changes, status) = parse_status(raw, top);
    let letters: Vec<(&str, &Path)> = (status.iter())
        .map(|(letters, path)| (letters.as_str(), path.as_path()))
        .collect();
    assert_eq!(
        letters,
        [
            (" M", Path::new("/top/a.txt")),
            ("??", Path::new("/top/b.txt")),
            ("C ", Path::new("/top/copy.txt")),
            (" A", Path::new("/top/ita.txt")),
            ("R ", Path::new("/top/new.txt")),
        ],
        "a rename's or copy's first name isn't an entry, nor is a field too short to be one"
    );
    assert_eq!(changes.len(), 5);
    assert_eq!(changes[Path::new("/top/a.txt")], Change::Modified);
    assert_eq!(changes[Path::new("/top/b.txt")], Change::Added);
    assert_eq!(changes[Path::new("/top/new.txt")], Change::Modified);
    assert_eq!(
        changes[Path::new("/top/ita.txt")],
        Change::Added,
        "git add -N's"
    );
}

#[test]
fn a_file_added_with_intent_to_add_is_new() {
    let dir = repo("intent-to-add");
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    commit_all(&dir, "first");
    fs::write(dir.join("new.txt"), "n\n").unwrap();
    run(&dir, &["add", "--intent-to-add", "new.txt"]);
    let snapshot = snapshot(&dir, &[]).unwrap();
    assert_eq!(snapshot.status, [(" A".to_owned(), dir.join("new.txt"))]);
    assert_eq!(
        snapshot.changes[&dir.join("new.txt")],
        Change::Added,
        "git add -N makes a new file, not a modified one"
    );
}

/// macOS won't make such a file.
#[cfg(target_os = "linux")]
#[test]
fn a_file_name_that_is_not_utf8_keeps_its_bytes() {
    let dir = repo("not-utf8");
    let name = OsStr::from_bytes(b"bad\xff.txt");
    fs::write(dir.join(name), "one\n").unwrap();
    commit_all(&dir, "first");
    fs::write(dir.join(name), "two\n").unwrap();
    let snapshot = snapshot(&dir, &[]).unwrap();
    assert_eq!(snapshot.status, [(" M".to_owned(), dir.join(name))]);
    assert_eq!(snapshot.changes[&dir.join(name)], Change::Modified);
}
