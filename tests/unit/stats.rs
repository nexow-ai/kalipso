//! Unit tests for `src/footer/stats.rs`. Compiled as its `tests` module through the `#[path]` there, so
//! they reach private items.

use super::*;
use crate::repo::git::tests::{repo, run};

#[test]
fn counts_the_code_and_reads_the_history() {
    let dir = repo("stats");
    fs::write(dir.join("main.rs"), "fn main() {}\n// TODO: more\n").unwrap();
    fs::write(dir.join("notes.md"), "# notes\n").unwrap();
    fs::write(dir.join(".hidden"), "left out\n").unwrap();
    fs::write(dir.join("image.png"), b"\x89PNG\0\0").unwrap();
    fs::write(dir.join("Cargo.lock"), "generated\n".repeat(50)).unwrap();
    assert!(
        collect(&dir).contains(&row("Lines", 3)),
        "counts before the first commit too"
    );
    run(&dir, &["add", "."]);
    run(&dir, &["commit", "-qm", "first"]);
    run(&dir, &["tag", "v1"]);
    run(
        &dir,
        &[
            "remote",
            "add",
            "origin",
            "https://me:secret@example.com/x.git",
        ],
    );

    run(&dir, &["commit", "-qm", "second", "--allow-empty"]);
    let rows = collect(&dir);
    assert!(rows.contains(&row("Latest tag", "v1, 1 commit since")));
    run(&dir, &["tag", "v2"]);
    let rows = collect(&dir);
    for wanted in [
        row("Files", 3),
        row("Lines", 3),
        row("Languages", "rs 66% · md 33%"),
        row("TODO/FIXME", 1),
        row("Commits", 2),
        row("Latest tag", "v2"),
        row("Contributors", 1),
        row("Branches", "1 local, 0 remote"),
        row("Stashes", 0),
        row("Remote", "https://example.com/x.git"),
    ] {
        assert!(rows.contains(&wanted), "{wanted} in {rows:#?}");
    }
    assert!(
        rows.iter()
            .any(|row| row.starts_with("Last commit") && row.contains("second"))
    );
    assert_eq!(
        without_credentials("git@github.com:a/b.git"),
        "git@github.com:a/b.git"
    );
}

#[test]
fn sizes_fit_in_four_columns() {
    for (bytes, shown) in [
        (0, "0B"),
        (999, "999B"),
        (1000, "1.0K"),
        (1536, "1.5K"),
        (420 * 1024 * 1024, "420M"),
        (16 * 1024 * 1024 * 1024, "16G"),
    ] {
        assert_eq!(size(bytes), shown);
    }
    assert_eq!(cut("rust-analyzer", 8), "rust-an…");
}

#[test]
fn reads_nvidia_smi_lines() {
    let mib = 1024 * 1024;
    assert_eq!(
        nvidia_line("23, 512, 4096"),
        Some(Gpu::Busy {
            percent: 23,
            used: 512 * mib,
            total: 4096 * mib
        })
    );
    assert_eq!(nvidia_line("[N/A], 512, 4096"), None);
}

#[test]
fn samples_this_process_and_the_machine() {
    let mut sampler = Sampler::new(false);
    std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
    let usage = sampler.sample(KALIPSO);
    let titles = |tiles: &[Tile]| tiles.iter().map(|tile| tile.title).collect::<Vec<_>>();
    assert_eq!(
        titles(&usage.machine),
        ["CPU", "RAM", "GPU", "Disk", "Download", "Upload"]
    );
    assert_eq!(
        titles(&usage.kalipso),
        [
            "CPU",
            "RAM",
            "Disk",
            "Processes",
            "Project tabs",
            "Programs"
        ]
    );
    assert_eq!(usage.machine[2].value, "n/a", "the GPU only on its tab");
    assert!(usage.kalipso[3].value.parse::<usize>().unwrap() >= 1);
    assert!(!usage.kalipso[5].lines.is_empty(), "this test is a program");
    assert_eq!(usage.machine[0].history.len(), 1);
    assert_eq!(sampler.sample(KALIPSO).machine[0].history.len(), 2);
}

#[test]
fn a_row_pads_its_label_to_thirteen_columns() {
    assert_eq!(row("Files", 3), "Files        3");
    assert_eq!(row("Contributors", 2), "Contributors 2");
    assert_eq!(
        row("A label too long", 1),
        "A label too long1",
        "a longer label isn't cut"
    );
}

#[test]
fn sizes_change_unit_and_decimals_where_they_would_not_fit() {
    for (bytes, shown) in [
        (1023, "1.0K"),
        (10_188, "9.9K"),
        (10_189, "10K"),
        (1_023_487, "999K"),
        (1_023_488, "1.0M"),
        (1024_u64.pow(4), "1.0T"),
        (1024_u64.pow(5), "1.0P"),
    ] {
        assert_eq!(size(bytes), shown, "{bytes} bytes");
    }
    assert_eq!(rated(1536), "1.5K/s");
    assert_eq!(rated(0), "0B/s");
}

#[test]
fn cut_counts_characters_and_marks_where_it_cut() {
    assert_eq!(cut("abc", 3), "abc", "what fits stays whole");
    assert_eq!(cut("abcd", 3), "ab…");
    assert_eq!(cut("héllo wörld", 5), "héll…", "letters, not bytes");
    assert_eq!(cut("", 4), "");
}

#[test]
fn remote_urls_lose_their_logins_and_keep_the_rest() {
    for (url, shown) in [
        (
            "https://ghp_token@github.com/a/b.git",
            "https://github.com/a/b.git",
        ),
        ("https://me:secret@host.com/x", "https://host.com/x"),
        ("ssh://git@github.com/a/b.git", "ssh://github.com/a/b.git"),
        (
            "https://github.com/a/b@c.git",
            "https://github.com/a/b@c.git",
        ),
        ("git@github.com:a/b.git", "git@github.com:a/b.git"),
        ("file:///srv/repo.git", "file:///srv/repo.git"),
        ("/srv/repo.git", "/srv/repo.git"),
        ("", ""),
    ] {
        assert_eq!(without_credentials(url), shown, "{url}");
    }
}

#[test]
fn nvidia_smi_lines_need_three_whole_numbers() {
    let mib = 1024 * 1024;
    let busy = |percent, used: u64, total: u64| {
        Some(Gpu::Busy {
            percent,
            used: used * mib,
            total: total * mib,
        })
    };
    assert_eq!(nvidia_line(" 0 , 0 , 0 "), busy(0, 0, 0), "spaces are fine");
    assert_eq!(nvidia_line("100, 24576, 24576"), busy(100, 24576, 24576));
    assert_eq!(
        nvidia_line("23, 512, 4096, 7"),
        busy(23, 512, 4096),
        "more fields are ignored"
    );
    for odd in ["", "23, 512", "23.5, 512, 4096", "-1, 512, 4096", "a, b, c"] {
        assert_eq!(nvidia_line(odd), None, "{odd:?}");
    }
}

#[test]
fn languages_are_the_four_biggest_and_lock_files_are_left_out() {
    let dir = crate::test_support::dir("stats-kinds");
    for (name, text) in [
        ("a.rs", "1\n2\n3\n4\n"),
        ("b.py", "1\n2\n"),
        ("c.go", "1\n2\n"),
        ("Makefile", "all:\n"),
        ("d.c", "int x;\n"),
        ("clock.rs", ""),
        ("yarn.lock", "x\n"),
        ("package-lock.json", "{}\n"),
        ("pnpm-lock.yaml", "x: y\n"),
    ] {
        fs::write(dir.join(name), text).unwrap();
    }
    assert_eq!(
        collect(&dir),
        [
            row("Files", 6),
            row("Lines", 10),
            row("Languages", "rs 40% · go 20% · py 20% · Makefile 10%"),
            row("TODO/FIXME", 0),
        ],
        "ties go by name, a file without an extension by its name, and outside a \
         repository there's no history"
    );
}

#[test]
fn big_and_binary_files_count_as_files_but_not_lines() {
    let dir = crate::test_support::dir("stats-big");
    let limit = MAX_FILE_BYTES as usize;
    fs::write(dir.join("fits.txt"), "x".repeat(limit - 1) + "\n").unwrap();
    fs::write(dir.join("big.txt"), "x".repeat(limit) + "\n").unwrap();
    fs::write(dir.join("image.dat"), b"a\0b\n").unwrap();
    let code = count(&dir);
    assert_eq!((code.files, code.lines, code.capped), (3, 1, false));
    assert_eq!(
        code.kinds,
        HashMap::from([("txt".to_owned(), 1)]),
        "only the file that was read has a kind"
    );
}

#[test]
fn todo_and_fixme_count_once_a_line_and_only_in_capitals() {
    let dir = crate::test_support::dir("stats-todos");
    let text = "TODO and FIXME\n// todo lower\nFIXME: x\nTODOS\n";
    fs::write(dir.join("notes.txt"), text).unwrap();
    assert_eq!(count(&dir).todos, 3);
}

#[test]
fn what_git_ignores_is_not_counted() {
    let dir = repo("stats-ignored");
    fs::write(dir.join(".gitignore"), "target/\n*.log\n").unwrap();
    fs::create_dir(dir.join("target")).unwrap();
    fs::write(dir.join("target/built.rs"), "fn x() {}\n".repeat(10)).unwrap();
    fs::write(dir.join("run.log"), "log\n").unwrap();
    fs::write(dir.join("main.rs"), "fn main() {}\n").unwrap();
    assert_eq!(
        collect(&dir),
        [
            row("Files", 1),
            row("Lines", 1),
            row("Languages", "rs 100%"),
            row("TODO/FIXME", 0),
        ],
        "and a repository with no commits has no history yet"
    );
}

#[test]
fn the_history_counts_tags_people_branches_and_stashes() {
    let dir = repo("stats-history");
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    run(&dir, &["add", "."]);
    run(&dir, &["commit", "-qm", "first"]);
    // Two tags on one commit: the higher version is the newest.
    run(&dir, &["tag", "v9"]);
    run(&dir, &["tag", "v10"]);
    run(&dir, &["commit", "-qm", "second", "--allow-empty"]);
    let other = ["-c", "user.name=other", "commit", "-qm", "third"];
    run(&dir, &[&other[..], &["--allow-empty"]].concat());
    run(&dir, &["branch", "feature"]);
    fs::write(dir.join("a.txt"), "two\n").unwrap();
    run(&dir, &["stash", "-q"]);
    let rows = collect(&dir);
    for wanted in [
        row("Commits", 3),
        row("Latest tag", "v10, 2 commits since"),
        row("Contributors", 2),
        row("Branches", "2 local, 0 remote"),
        row("Stashes", 1),
    ] {
        assert!(rows.contains(&wanted), "{wanted} in {rows:#?}");
    }
    let value = |label: &str| {
        (rows.iter())
            .find_map(|row| row.strip_prefix(&format!("{label:<13}")))
            .unwrap_or_else(|| panic!("{label} in {rows:#?}"))
            .to_owned()
    };
    assert!(
        value("Last commit").contains(" third ("),
        "the newest commit"
    );
    let started = value("Started");
    let date = started.split(' ').next().unwrap();
    assert!(
        date.len() == 10 && date.chars().filter(|c| *c == '-').count() == 2,
        "the first commit's date: {started}"
    );
    assert!(
        !rows.iter().any(|row| row.starts_with("Remote")),
        "no remote, no row"
    );
}

#[test]
fn a_family_is_its_root_then_every_process_under_it() {
    let mut child = Command::new("sleep").arg("5").spawn().unwrap();
    let mut system = System::new();
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let me = Pid::from_u32(std::process::id());
    let child_pid = Pid::from_u32(child.id());
    let mine = family(&system, me);
    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(mine[0], me, "the root comes first");
    assert!(mine.contains(&child_pid), "its child is in it");
    assert_eq!(
        family(&system, child_pid),
        [child_pid],
        "a process with no children is alone"
    );
}
