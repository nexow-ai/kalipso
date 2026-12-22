//! Unit tests for `src/project/search.rs`. Compiled as its `tests` module through the `#[path]` there, so
//! they reach private items.

use super::*;

#[test]
fn search_skips_ignored_and_secret_files() {
    let root = crate::test_support::dir("search");
    fs::create_dir_all(root.join(".git")).unwrap();
    fs::write(root.join(".gitignore"), "ignored.txt\n").unwrap();
    fs::write(root.join(".git/config"), "needle").unwrap();
    fs::write(root.join("ignored.txt"), "needle").unwrap();
    fs::write(root.join(".env"), "needle=secret").unwrap();
    fs::write(root.join("id_rsa"), "needle").unwrap();
    fs::write(root.join(".env.example"), "needle=placeholder").unwrap();
    fs::write(root.join("plain.txt"), "first\nthe needle here\n").unwrap();
    fs::write(root.join("binary.bin"), b"needle\xff\xfe").unwrap();

    let pattern = regex::Regex::new("need.e").unwrap();
    let (hits, more) = search_files(&root, &root, &pattern, 10);
    let mut found: Vec<String> = hits
        .iter()
        .map(|hit| format!("{}:{}: {}", hit.path, hit.line, hit.text))
        .collect();
    found.sort();
    assert_eq!(
        found,
        [
            ".env.example:1: needle=placeholder",
            "plain.txt:2: the needle here"
        ]
    );
    assert!(!more);
    let (hits, more) = search_files(&root, &root, &pattern, 1);
    assert_eq!((hits.len(), more), (1, true));
}

#[test]
fn every_kind_of_secret_is_skipped_but_its_templates_and_negated_ignores_are_not() {
    for secret in [
        ".env.local",
        ".ENV",
        "id_ed25519.pub",
        "id_ecdsa",
        "server.PEM",
        "tls.key",
        "cert.p12",
        "cert.pfx",
        ".netrc",
        ".npmrc",
        ".pypirc",
        "credentials",
    ] {
        assert!(is_secret_name(secret), "{secret}");
    }
    for plain in [".env.sample", ".env.template", "keys.rs", "environment.md"] {
        assert!(!is_secret_name(plain), "{plain}");
    }

    let root = crate::test_support::dir("search-more");
    fs::create_dir_all(root.join("logs/.ssh")).unwrap();
    fs::write(root.join(".gitignore"), "logs/*\n!logs/keep.log\n").unwrap();
    fs::write(root.join("logs/drop.log"), "needle").unwrap();
    fs::write(root.join("logs/keep.log"), "needle").unwrap();
    fs::write(root.join("logs/.ssh/config"), "needle").unwrap();
    fs::write(root.join("long.txt"), format!("needle{}", "x".repeat(1000))).unwrap();
    let huge = "needle\n".repeat(SEARCH_MAX_FILE_BYTES as usize / 7 + 1);
    fs::write(root.join("huge.txt"), huge).unwrap();

    let pattern = regex::Regex::new("needle").unwrap();
    let (mut hits, _) = search_files(&root, &root, &pattern, 10);
    hits.sort_by(|a, b| a.path.cmp(&b.path));
    let paths: Vec<&str> = hits.iter().map(|hit| hit.path.as_str()).collect();
    assert_eq!(
        paths,
        ["logs/keep.log", "long.txt"],
        "ignored, over 2 MiB, or in an ignored folder"
    );
    assert_eq!(hits[1].text.chars().count(), SEARCH_MAX_LINE_CHARS);
    let (hits, _) = search_files(&root, &root.join("logs"), &pattern, 10);
    assert_eq!(
        hits.len(),
        1,
        "a subfolder search still names paths from the root"
    );
    assert_eq!(hits[0].path, "logs/keep.log");
}

/// Each hit as `path:line: text`, sorted, and whether there were more.
fn found(root: &Path, pattern: &str, limit: usize) -> (Vec<String>, bool) {
    let pattern = regex::Regex::new(pattern).unwrap();
    let (hits, more) = search_files(root, root, &pattern, limit);
    let mut found: Vec<String> = (hits.iter())
        .map(|hit| format!("{}:{}: {}", hit.path, hit.line, hit.text))
        .collect();
    found.sort();
    (found, more)
}

/// Writes `text` to `name` under `root`, making its folders.
fn put(root: &Path, name: &str, text: &str) {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[test]
fn patterns_match_line_by_line_as_given() {
    let root = crate::test_support::dir("search-patterns");
    put(
        &root,
        "notes.txt",
        "Needle one\nneedle two\nhay needle\na.b\naxb\n",
    );
    let lines = |pattern: &str| found(&root, pattern, 10).0;
    assert_eq!(
        lines("needle"),
        ["notes.txt:2: needle two", "notes.txt:3: hay needle"],
        "case matters unless asked"
    );
    assert_eq!(lines("(?i)needle").len(), 3);
    assert_eq!(
        lines("^needle"),
        ["notes.txt:2: needle two"],
        "^ is the start of each line"
    );
    assert_eq!(lines("needle$"), ["notes.txt:3: hay needle"]);
    assert_eq!(
        lines(&regex::escape("a.b")),
        ["notes.txt:4: a.b"],
        "a literal"
    );
    assert_eq!(lines("a.b"), ["notes.txt:4: a.b", "notes.txt:5: axb"]);
}

#[test]
fn every_match_has_its_line_number_from_one_and_loses_its_line_ending() {
    let root = crate::test_support::dir("search-lines");
    put(
        &root,
        "src/deep/a.rs",
        "x\r\nneedle\r\ny\r\nneedle again\r\n",
    );
    put(&root, "b.txt", "needle");
    put(&root, "empty.txt", "");
    let pattern = regex::Regex::new("needle").unwrap();
    let (hits, _) = search_files(&root, &root, &pattern, 10);
    let in_a: Vec<(usize, &str)> = (hits.iter())
        .filter(|hit| hit.path == "src/deep/a.rs")
        .map(|hit| (hit.line, hit.text.as_str()))
        .collect();
    assert_eq!(
        in_a,
        [(2, "needle"), (4, "needle again")],
        "in order, no \\r"
    );
    assert_eq!(
        found(&root, "needle", 10).0,
        [
            "b.txt:1: needle",
            "src/deep/a.rs:2: needle",
            "src/deep/a.rs:4: needle again"
        ]
    );
}

#[test]
fn the_limit_counts_matches_and_says_when_some_were_left() {
    let root = crate::test_support::dir("search-limit");
    put(&root, "one.txt", "needle\nneedle\n");
    assert_eq!(found(&root, "needle", 2).0.len(), 2);
    assert!(
        !found(&root, "needle", 2).1,
        "exactly the limit leaves nothing out"
    );
    assert_eq!(
        found(&root, "needle", 1),
        (vec!["one.txt:1: needle".to_owned()], true)
    );
    assert_eq!(found(&root, "needle", 0), (vec![], true));
    assert_eq!(found(&root, "nothing", 0), (vec![], false));
}

#[test]
fn nested_gitignores_and_their_exceptions_are_honored() {
    let root = crate::test_support::dir("search-nested-ignore");
    put(&root, ".gitignore", "*.log\nbuild/\n");
    put(&root, "sub/.gitignore", "local.txt\n!keep.log\n");
    for name in [
        "top.log",
        "sub/keep.log",
        "sub/drop.log",
        "sub/local.txt",
        "local.txt",
        "build/out.txt",
        "sub/build/out.txt",
    ] {
        put(&root, name, "needle");
    }
    let paths: Vec<String> = (found(&root, "needle", 10).0.into_iter())
        .map(|hit| hit.split(':').next().unwrap().to_owned())
        .collect();
    assert_eq!(
        paths,
        ["local.txt", "sub/keep.log"],
        "a folder's own rules win over the ones above it"
    );
}

#[test]
fn hidden_files_are_searched_but_git_folders_and_links_are_not() {
    let root = crate::test_support::dir("search-hidden");
    let outside = crate::test_support::dir("search-hidden-outside");
    put(&outside, "far.txt", "needle");
    put(&root, ".eslintrc", "needle");
    put(&root, ".config/tool.toml", "needle");
    put(&root, "vendor/lib/.git/HEAD", "needle");
    put(&root, ".git/info", "needle");
    std::os::unix::fs::symlink(outside.join("far.txt"), root.join("link.txt")).unwrap();
    std::os::unix::fs::symlink(&outside, root.join("linked")).unwrap();
    assert_eq!(
        found(&root, "needle", 10).0,
        [".config/tool.toml:1: needle", ".eslintrc:1: needle"],
        "nothing through a link, and no .git anywhere"
    );
}

#[test]
fn a_file_right_at_the_size_limit_is_searched_and_long_lines_are_cut_by_characters() {
    let root = crate::test_support::dir("search-size");
    let size = SEARCH_MAX_FILE_BYTES as usize;
    put(
        &root,
        "exact.txt",
        &format!("needle\n{}", "x".repeat(size - 7)),
    );
    put(
        &root,
        "over.txt",
        &format!("needle\n{}", "x".repeat(size - 6)),
    );
    put(&root, "wide.txt", &format!("needle{}", "é".repeat(400)));
    let pattern = regex::Regex::new("needle").unwrap();
    let (mut hits, _) = search_files(&root, &root, &pattern, 10);
    hits.sort_by(|a, b| a.path.cmp(&b.path));
    let paths: Vec<&str> = hits.iter().map(|hit| hit.path.as_str()).collect();
    assert_eq!(paths, ["exact.txt", "wide.txt"], "one byte over is skipped");
    let wide = &hits[1].text;
    assert_eq!(wide.chars().count(), SEARCH_MAX_LINE_CHARS);
    assert!(wide.starts_with("needle") && wide.ends_with('é'));
}

#[test]
fn secrets_are_skipped_in_any_folder_and_by_any_folder_name() {
    let root = crate::test_support::dir("search-secret-folders");
    for name in [
        "config/.env.production",
        "deploy/certs/server.pem",
        ".aws/credentials",
        "credentials/notes.txt",
        "docs/.env.example",
        "src/env.rs",
    ] {
        put(&root, name, "needle");
    }
    let paths: Vec<String> = (found(&root, "needle", 10).0.into_iter())
        .map(|hit| hit.split(':').next().unwrap().to_owned())
        .collect();
    assert_eq!(paths, ["docs/.env.example", "src/env.rs"]);
    assert!(is_sensitive(&root, &root.join(".git/config")));
    assert!(!is_sensitive(&root, &root.join("src/env.rs")));
}
