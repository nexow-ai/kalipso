//! Unit tests for `src/project/tasks.rs`. Compiled as its `tests` module through the `#[path]` there, so
//! they reach private items.

use super::*;

#[test]
fn it_finds_scripts_with_the_lockfile_runner_cargo_and_make_targets() {
    let dir = crate::test_support::dir("tasks");
    assert!(find(&dir).is_empty());

    let package = r#"{"scripts": {"dev": "vite", "build": "vite build"}}"#;
    fs::write(dir.join("package.json"), package).unwrap();
    fs::write(dir.join("pnpm-lock.yaml"), "").unwrap();
    fs::write(dir.join("Cargo.toml"), "").unwrap();
    let makefile = ".PHONY: all\nCC := gcc\nall: app\n\tgcc -o app\n%.o: %.c\napp-test:\n";
    fs::write(dir.join("Makefile"), makefile).unwrap();
    assert_eq!(
        find(&dir),
        [
            "pnpm run dev",
            "pnpm run build",
            "cargo build",
            "cargo test",
            "cargo run",
            "cargo clippy",
            "make all",
            "make app-test",
        ]
    );
}

/// A fresh folder holding `files`, each with its text.
fn project(name: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
    let dir = crate::test_support::dir(&format!("tasks-{name}"));
    for (file, text) in files {
        fs::write(dir.join(file), text).unwrap();
    }
    dir
}

#[test]
fn each_lockfile_picks_its_runner_and_npm_is_the_default() {
    let package = r#"{"scripts": {"dev": "vite"}}"#;
    for (lock, runner) in [
        (None, "npm"),
        (Some("yarn.lock"), "yarn"),
        (Some("bun.lock"), "bun"),
        (Some("bun.lockb"), "bun"),
        (Some("package-lock.json"), "npm"),
    ] {
        let mut files = vec![("package.json", package)];
        files.extend(lock.map(|lock| (lock, "")));
        let dir = project(
            &format!("runner-{runner}-{}", lock.unwrap_or("none")),
            &files,
        );
        assert_eq!(find(&dir), [format!("{runner} run dev")], "{lock:?}");
    }
    let both = project(
        "runner-both",
        &[
            ("package.json", package),
            ("yarn.lock", ""),
            ("pnpm-lock.yaml", ""),
        ],
    );
    assert_eq!(find(&both), ["pnpm run dev"], "pnpm's lockfile wins");
}

#[test]
fn scripts_keep_the_order_of_the_file() {
    let package = r#"{"scripts": {"zeta": "z", "alpha": "a", "mid": "m"}}"#;
    let dir = project("order", &[("package.json", package)]);
    assert_eq!(find(&dir), ["npm run zeta", "npm run alpha", "npm run mid"]);
}

#[test]
fn package_files_without_usable_scripts_add_nothing() {
    for (name, package) in [
        ("no-scripts", r#"{"name": "x"}"#),
        ("empty-scripts", r#"{"scripts": {}}"#),
        ("list-scripts", r#"{"scripts": ["dev"]}"#),
        ("broken", r#"{"scripts": {"dev": "#),
        ("not-an-object", "[1]"),
    ] {
        let dir = project(&format!("package-{name}"), &[("package.json", package)]);
        assert!(find(&dir).is_empty(), "{name}");
    }
}

#[test]
fn make_targets_leave_out_variables_recipes_comments_and_patterns() {
    let makefile = "\
# build: everything\n\
CC := gcc\n\
CFLAGS = -O2 -Wall\n\
PREFIX ?= /usr\n\
VAR = a:b\n\
.PHONY: all test\n\
all: app\n\
\techo a:b\n\
%.o: %.c\n\
$(OUT): app\n\
two words: x\n\
out/app.o: app.c\n\
test::\n\
release-1.0:\r\n\
café:\n\
";
    let targets: Vec<&str> = make_targets(makefile).collect();
    assert_eq!(
        targets,
        ["all", "out/app.o", "test", "release-1.0", "café"],
        "double-colon rules and CRLF lines count too"
    );
    assert_eq!(make_targets("").count(), 0);
}

#[test]
fn a_lowercase_makefile_is_read_when_there_is_no_capitalised_one() {
    let dir = project("lowercase-make", &[("makefile", "build:\n\tcc\n")]);
    assert_eq!(find(&dir), ["make build"]);
    let other = project("gnumakefile", &[("GNUmakefile", "build:\n\tcc\n")]);
    assert!(
        find(&other).is_empty(),
        "only Makefile and makefile are read"
    );
}

#[test]
fn every_kind_of_task_comes_in_one_order() {
    let dir = project(
        "all-kinds",
        &[
            ("Makefile", "lint:\n"),
            ("Cargo.toml", "[package]\n"),
            ("package.json", r#"{"scripts": {"dev": "vite"}}"#),
        ],
    );
    assert_eq!(
        find(&dir),
        [
            "npm run dev",
            "cargo build",
            "cargo test",
            "cargo run",
            "cargo clippy",
            "make lint"
        ],
        "package.json, then Cargo.toml, then the Makefile"
    );
}

#[test]
fn a_justfile_lists_its_recipes_only_when_just_is_installed() {
    let installed = std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join("just").is_file()));
    for (index, name) in ["justfile", "Justfile", ".justfile"]
        .into_iter()
        .enumerate()
    {
        let dir = project(
            &format!("just-{index}"),
            &[(name, "build:\n\techo b\n\ntest:\n\techo t\n")],
        );
        let expected: &[&str] = if installed {
            &["just build", "just test"]
        } else {
            &[]
        };
        assert_eq!(find(&dir), expected, "{name}, just installed: {installed}");
    }
}
