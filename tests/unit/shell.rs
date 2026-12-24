//! Unit tests for `src/panes/shell.rs`. Compiled as its `tests` module through the `#[path]` there, so
//! they reach private items. They run the real zsh and bash, where they're installed.

use super::*;
use std::process::Command;

/// Kali's two-line zsh prompt, from its .zshrc.
const KALI: &str = "%F{%(#.blue.green)}┌──(%B%F{%(#.red.blue)}%n㉿%m%b%F{%(#.blue.green)})-[%B%F{reset}%(6~.%-1~/…/%4~.%5~)%b%F{%(#.blue.green)}]\n└─%B%(#.%F{red}#.%F{blue}$)%b%F{reset} ";

/// A repository on branch `feat/x`, in a folder of its own.
fn repo(name: &str) -> PathBuf {
    let dir = crate::test_support::dir(&format!("shell-{name}"));
    let git = |args: &[&str]| {
        Command::new("git")
            .args(args)
            .current_dir(&dir)
            .output()
            .unwrap()
    };
    git(&["init", "-q", "-b", "feat/x"]);
    dir
}

/// `shell`'s output for `args` in `dir`, or `None` if `shell` isn't installed.
fn run(shell: &str, args: &[&str], dir: &Path, env: &[(&str, &str)]) -> Option<String> {
    let out = Command::new(shell)
        .args(args)
        .current_dir(dir)
        .env_remove("PROMPT_COMMAND")
        .envs(env.iter().copied())
        .output()
        .ok()?;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    Some(String::from_utf8(out.stdout).unwrap())
}

/// What a prompt shows, without its colors and its marks for zero-width text.
fn visible(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\x1b' => {
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            '\x01' | '\x02' => {}
            c => out.push(c),
        }
    }
    out
}

/// zsh's PROMPT once `branch.zsh` has hooked `prompt`, and what it shows in `dir`.
fn zsh(prompt: &str, dir: &Path) -> Option<(String, String)> {
    let script = format!(
        "{}\nPROMPT=$KALIPSO_TEST_PROMPT\n_kalipso_branch\nprint -rn -- $PROMPT $'\\0' \"${{(%)${{(e)PROMPT}}}}\"",
        ZSH[3].1
    );
    let out = run(
        "zsh",
        &["-f", "-c", &script],
        dir,
        &[("KALIPSO_TEST_PROMPT", prompt)],
    )?;
    let (hooked, shown) = out.split_once(" \0 ")?;
    Some((hooked.to_owned(), visible(shown)))
}

#[cfg(unix)]
#[test]
fn zsh_shows_the_branch_after_the_directory() {
    let dir = repo("zsh");
    let Some((hooked, shown)) = zsh(KALI, &dir) else {
        eprintln!("no zsh: skipped");
        return;
    };
    // After Kali's -[dir], another bracket, and the prompt's own green back for it.
    assert!(
        hooked.contains("%b%F{%(#.blue.green)}]${_kalipso_b:+-[}%F{13}${_kalipso_b}%F{%(#.blue.green)}${_kalipso_b:+]}\n└─"),
        "{hooked}"
    );
    let folder = dir.file_name().unwrap().to_str().unwrap();
    assert!(
        shown.contains(&format!("{folder}]-[feat/x]\n└─")),
        "{shown}"
    );

    // A one-line prompt: a space, then the bracket.
    let (_, shown) = zsh("%n@%m:%~%# ", &dir).unwrap();
    assert!(shown.ends_with(&format!("{folder} [feat/x]% ")), "{shown}");
    // Outside a repository, nothing.
    let (_, shown) = zsh("%n@%m:%~%# ", &std::env::temp_dir()).unwrap();
    assert!(!shown.contains('['), "{shown}");
    // A window title's directory is skipped for the prompt's own.
    let (hooked, _) = zsh("%{\x1b]0;%~\x07%}%~%# ", &dir).unwrap();
    assert!(
        hooked.starts_with("%{\x1b]0;%~\x07%}%~${_kalipso_b"),
        "{hooked}"
    );
    // Prompts that show git already, or no directory, stay as they are.
    for prompt in ["%~ $(git_prompt_info)%# ", "%n@%m%# "] {
        assert_eq!(zsh(prompt, &dir).unwrap().0, prompt);
    }
}

#[cfg(unix)]
#[test]
fn bash_shows_the_branch_after_the_directory() {
    let dir = repo("bash");
    // Debian's, with the window title it sets in front.
    let debian =
        r"\[\e]0;\u@\h: \w\a\]\[\033[01;32m\]\u@\h\[\033[00m\]:\[\033[01;34m\]\w\[\033[00m\]\$ ";
    // ${PS1@P}, what the prompt shows, is bash 4.4's: macOS's bash 3.2 checks the hook only.
    let script = "PS1=$KALIPSO_TEST_PROMPT; eval \"$KALIPSO_PROMPT\"; printf '%s\\0' \"$PS1\"; \
        ((BASH_VERSINFO[0] * 100 + BASH_VERSINFO[1] >= 404)) && printf '%s' \"${PS1@P}\"; true";
    let env = [("KALIPSO_PROMPT", BASH), ("KALIPSO_TEST_PROMPT", debian)];
    let Some(out) = run("bash", &["--norc", "--noprofile", "-c", script], &dir, &env) else {
        eprintln!("no bash: skipped");
        return;
    };
    let (hooked, shown) = out.split_once('\0').unwrap();
    assert!(
        hooked.ends_with(
            r"\w\[\033[00m\]${_kalipso_b:+ [}\[\e[95m\]${_kalipso_b}\[\033[00m\]${_kalipso_b:+]}\$ "
        ),
        "{hooked}"
    );
    let folder = dir.file_name().unwrap().to_str().unwrap();
    if !shown.is_empty() {
        assert!(
            visible(shown).ends_with(&format!("{folder} [feat/x]$ ")),
            "{shown}"
        );
    }
}

/// An empty program named `name`, in a folder of its own, that `hook` takes for that shell
/// whether or not it is installed.
fn fake_shell(folder: &str, name: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = crate::test_support::dir(&format!("shell-{folder}")).join(name);
    fs::write(&path, "#!/bin/sh\n").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// A command for the shell at `shell`, without the variables the hook reads or sets, which the
/// test run may have from a Kalipso terminal.
fn command_for(shell: &Path) -> CommandBuilder {
    let mut command = CommandBuilder::new_default_prog();
    for key in [
        "PROMPT_COMMAND",
        "KALIPSO_PROMPT",
        "ZDOTDIR",
        "KALIPSO_USER_ZDOTDIR",
    ] {
        command.env_remove(key);
    }
    command.env("SHELL", shell);
    command
}

fn env(command: &CommandBuilder, key: &str) -> Option<String> {
    (command.get_env(key))
        .and_then(|value| value.to_str())
        .map(str::to_owned)
}

#[test]
fn shells_get_the_hook_and_zsh_its_startup_files() {
    let mut command = command_for(&fake_shell("hook-bash", "bash"));
    command.env("PROMPT_COMMAND", "history -a");
    hook(&mut command);
    assert_eq!(
        env(&command, "PROMPT_COMMAND").as_deref(),
        Some("history -a\neval \"$KALIPSO_PROMPT\"")
    );
    assert_eq!(env(&command, "KALIPSO_PROMPT").as_deref(), Some(BASH));
    // A bash hooked already, as the window's are, is hooked once.
    let mut again = command.clone();
    hook(&mut again);
    assert_eq!(again, command);

    let mut command = command_for(&fake_shell("hook-zsh", "zsh"));
    command.env("ZDOTDIR", "/home/someone/.config/zsh");
    hook(&mut command);
    let dir = PathBuf::from(command.get_env("ZDOTDIR").unwrap());
    // By the settings: each test has its own.
    assert!(dir.ends_with("shell/zsh"), "{dir:?}");
    for (name, text) in ZSH {
        assert_eq!(fs::read_to_string(dir.join(name)).unwrap(), text, "{name}");
    }
    let own = env(&command, "KALIPSO_USER_ZDOTDIR");
    assert_eq!(own.as_deref(), Some("/home/someone/.config/zsh"));
}

#[test]
fn bash_gets_the_hook_alone_or_after_its_own_prompt_command() {
    let bash = fake_shell("bash-alone", "bash");
    let hooked = |before: Option<&str>| {
        let mut command = command_for(&bash);
        if let Some(before) = before {
            command.env("PROMPT_COMMAND", before);
        }
        hook(&mut command);
        env(&command, "PROMPT_COMMAND")
    };
    let alone = Some(r#"eval "$KALIPSO_PROMPT""#.to_owned());
    assert_eq!(hooked(None), alone);
    assert_eq!(hooked(Some("")), alone, "no empty line before it");
    assert_eq!(hooked(Some("  \t")), alone);
    let mine = r#"date; eval "$KALIPSO_PROMPT"; history -a"#;
    let mut command = command_for(&bash);
    command.env("PROMPT_COMMAND", mine);
    hook(&mut command);
    assert_eq!(
        env(&command, "PROMPT_COMMAND").as_deref(),
        Some(mine),
        "hooked already"
    );
    assert_eq!(env(&command, "KALIPSO_PROMPT"), None, "so nothing is added");
}

#[test]
fn zsh_without_a_zdotdir_of_the_users_reads_their_files_from_home() {
    let mut command = command_for(&fake_shell("zsh-home", "zsh"));
    hook(&mut command);
    assert!(env(&command, "ZDOTDIR").is_some_and(|dir| dir.ends_with("shell/zsh")));
    assert_eq!(
        env(&command, "KALIPSO_USER_ZDOTDIR"),
        None,
        "the startup files fall back to HOME"
    );
}

#[test]
fn other_shells_are_left_as_they_are() {
    for name in ["fish", "sh", "nu", "zsh-5.9"] {
        let mut command = command_for(&fake_shell(&format!("other-{name}"), name));
        command.env("PROMPT_COMMAND", "history -a");
        let before = command.clone();
        hook(&mut command);
        assert_eq!(command, before, "{name}");
    }
}

#[test]
fn startup_files_are_written_where_missing_or_changed_and_otherwise_left_alone() {
    let dir = crate::test_support::dir("shell-write").join("deep/zsh");
    write(&dir).unwrap();
    for (name, text) in ZSH {
        assert_eq!(fs::read_to_string(dir.join(name)).unwrap(), text, "{name}");
    }
    fs::write(dir.join(".zshrc"), "changed").unwrap();
    let old = std::time::SystemTime::UNIX_EPOCH;
    let zshenv = dir.join(".zshenv");
    (fs::File::options().write(true).open(&zshenv).unwrap())
        .set_modified(old)
        .unwrap();
    write(&dir).unwrap();
    assert_eq!(
        fs::read_to_string(dir.join(".zshrc")).unwrap(),
        ZSH[2].1,
        "written again"
    );
    let modified = fs::metadata(&zshenv).unwrap().modified().unwrap();
    assert_eq!(modified, old, "an unchanged file isn't touched");
}

#[test]
fn zsh_startup_files_go_in_the_tests_own_settings_folder() {
    let dir = zdotdir();
    let tests = crate::test_support::dir("shell-zdotdir");
    assert!(dir.ends_with("shell/zsh"), "{dir:?}");
    assert!(
        dir.starts_with(tests.parent().unwrap()),
        "never the user's: {dir:?}"
    );
}

#[cfg(unix)]
#[test]
fn x_exits_unless_it_is_the_users_already() {
    let dir = repo("x");
    let zsh = |before: &str| {
        run(
            "zsh",
            &["-f", "-c", &format!("{before}\n{}\nwhence -v x", ZSH[3].1)],
            &dir,
            &[],
        )
    };
    let bash = |before: &str| {
        run(
            "bash",
            // Interactive, as a terminal's bash is, it sees aliases.
            &[
                "-c",
                &format!("shopt -s expand_aliases\n{before}\n{BASH}\nalias x"),
            ],
            &dir,
            &[],
        )
    };
    if let Some(out) = zsh("") {
        assert_eq!(out, "x is an alias for exit\n");
        assert!(
            zsh("x() { :; }")
                .unwrap()
                .starts_with("x is a shell function")
        );
    }
    if let Some(out) = bash("") {
        assert_eq!(out, "alias x='exit'\n");
        assert_eq!(bash("alias x=xdg-open").unwrap(), "alias x='xdg-open'\n");
    }
}

/// Runs `git` in `dir` without the user's settings or hooks.
fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=k",
            "-c",
            "user.email=k@k",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// bash's PS1 once `branch.bash` has hooked `prompt` in `dir`, and what it shows there with
/// bash 4.4 or later, else nothing.
fn bash(prompt: &str, dir: &Path) -> Option<(String, String)> {
    let script = "PS1=$KALIPSO_TEST_PROMPT; eval \"$KALIPSO_PROMPT\"; printf '%s\\0' \"$PS1\"; \
        ((BASH_VERSINFO[0] * 100 + BASH_VERSINFO[1] >= 404)) && printf '%s' \"${PS1@P}\"; true";
    let env = [("KALIPSO_PROMPT", BASH), ("KALIPSO_TEST_PROMPT", prompt)];
    let out = run("bash", &["--norc", "--noprofile", "-c", script], dir, &env)?;
    let (hooked, shown) = out.split_once('\0')?;
    Some((hooked.to_owned(), visible(shown)))
}

#[cfg(unix)]
#[test]
fn without_a_branch_the_prompt_shows_the_commit() {
    let dir = repo("detached");
    git(
        &dir,
        &["commit", "-q", "--allow-empty", "--no-verify", "-m", "x"],
    );
    git(&dir, &["checkout", "-q", "--detach"]);
    let commit = git(&dir, &["rev-parse", "--short", "HEAD"]);
    let zsh = format!("{}\n_kalipso_branch\nprint -rn -- $_kalipso_b", ZSH[3].1);
    if let Some(out) = run("zsh", &["-f", "-c", &zsh], &dir, &[]) {
        assert_eq!(out, commit);
    }
    let bash = "eval \"$KALIPSO_PROMPT\"; printf %s \"$_kalipso_b\"";
    if let Some(out) = run(
        "bash",
        &["--norc", "-c", bash],
        &dir,
        &[("KALIPSO_PROMPT", BASH)],
    ) {
        assert_eq!(out, commit);
    }
}

#[cfg(unix)]
#[test]
fn a_percent_in_the_branch_shows_as_itself_in_zsh() {
    let dir = repo("percent");
    git(&dir, &["symbolic-ref", "HEAD", "refs/heads/50%off"]);
    let Some((_, shown)) = zsh("%~%# ", &dir) else {
        eprintln!("no zsh: skipped");
        return;
    };
    assert!(shown.ends_with(" [50%off]% "), "{shown}");
}

#[cfg(unix)]
#[test]
fn zsh_hooks_a_prompt_once_and_leaves_it_when_the_right_prompt_shows_git() {
    let dir = repo("zsh-once");
    let prompt = |setup: &str| {
        let script = format!(
            "{}\n{setup}\n_kalipso_branch\n_kalipso_branch\nprint -rn -- $PROMPT",
            ZSH[3].1
        );
        run("zsh", &["-f", "-c", &script], &dir, &[])
    };
    let Some(twice) = prompt("PROMPT='%~%# '") else {
        eprintln!("no zsh: skipped");
        return;
    };
    let once = "%~${_kalipso_b:+ [}%F{13}${_kalipso_b}%f${_kalipso_b:+]}%# ";
    assert_eq!(twice, once, "hooked once, its color given back after");
    let right = prompt("PROMPT='%~%# '; RPROMPT='$(starship prompt --right)'").unwrap();
    assert_eq!(right, "%~%# ", "the right prompt shows git already");
    for dir_form in ["%/", "%d", "%c", "%C", "%.", "%3~", "%-1~"] {
        let hooked = prompt(&format!("PROMPT='{dir_form} '")).unwrap();
        assert!(
            hooked.starts_with(&format!("{dir_form}${{_kalipso_b:+ [}}")),
            "{hooked}"
        );
    }
}

#[cfg(unix)]
#[test]
fn bash_hooks_kalis_bracketed_prompt_and_leaves_prompts_it_cannot_place() {
    let dir = repo("bash-kali");
    let kali = r"┌──(\u㉿\h)-[\w]\n└─\$ ";
    let Some((hooked, shown)) = bash(kali, &dir) else {
        eprintln!("no bash: skipped");
        return;
    };
    let expected = r"┌──(\u㉿\h)-[\w]${_kalipso_b:+-[}\[\e[95m\]${_kalipso_b}\[\e[39m\]${_kalipso_b:+]}\n└─\$ ";
    assert_eq!(
        hooked, expected,
        "after a bracket, another; the default color after"
    );
    let folder = dir.file_name().unwrap().to_str().unwrap();
    if !shown.is_empty() {
        assert!(
            shown.ends_with(&format!("{folder}]-[feat/x]\n└─$ ")),
            "{shown}"
        );
    }
    let (hooked, _) = bash(r"\W\$ ", &dir).unwrap();
    assert_eq!(
        hooked,
        r"\W${_kalipso_b:+ [}\[\e[95m\]${_kalipso_b}\[\e[39m\]${_kalipso_b:+]}\$ "
    );
    for prompt in [
        r"\u@\h \$ ",
        r"\w $(__git_ps1)\$ ",
        "$(starship prompt)",
        expected,
    ] {
        assert_eq!(bash(prompt, &dir).unwrap().0, prompt, "{prompt}");
    }
}

#[cfg(unix)]
#[test]
fn zsh_runs_the_users_own_startup_files_in_order_and_gives_zdotdir_back() {
    let base = crate::test_support::dir("shell-chain");
    let (kalipso, user, home) = (base.join("kalipso"), base.join("user"), base.join("home"));
    write(&kalipso).unwrap();
    fs::create_dir_all(&user).unwrap();
    fs::create_dir_all(&home).unwrap();
    for (name, word) in [
        (".zshenv", "env"),
        (".zprofile", "profile"),
        (".zshrc", "rc"),
        (".zlogin", "login"),
    ] {
        fs::write(user.join(name), format!("print -rn -- '{word} '\n")).unwrap();
    }
    let path = |dir: &Path| dir.to_str().unwrap().to_owned();
    let env = [
        ("ZDOTDIR", path(&kalipso)),
        ("KALIPSO_USER_ZDOTDIR", path(&user)),
        ("HOME", path(&home)),
    ];
    let env = env.each_ref().map(|(key, value)| (*key, value.as_str()));
    let script =
        r#"print -r -- "ZDOTDIR=$ZDOTDIR user=${KALIPSO_USER_ZDOTDIR-none} x=$aliases[x]""#;
    let Some(out) = run("zsh", &["-l", "-i", "-c", script], &base, &env) else {
        eprintln!("no zsh: skipped");
        return;
    };
    let expected = format!(
        "env profile rc login ZDOTDIR={} user=none x=exit\n",
        path(&user)
    );
    assert_eq!(
        out, expected,
        "each of the user's files, then theirs is ZDOTDIR again"
    );
}

/// What `shell` prints to its standard output, interactive, reading `input` with nothing but
/// `env` and a PATH, or `None` if it isn't installed.
fn session(shell: &str, args: &[&str], input: &str, env: &[(&str, &str)]) -> Option<String> {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = Command::new(shell)
        .args(args)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .envs(env.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    child.stdin.take()?.write_all(input.as_bytes()).unwrap();
    Some(String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap())
}

#[test]
fn a_reopened_shell_runs_what_it_was_running_once_and_keeps_it_to_itself() {
    let base = crate::test_support::dir("shell-resume");
    let (kalipso, home) = (base.join("kalipso"), base.join("home"));
    write(&kalipso).unwrap();
    fs::create_dir_all(&home).unwrap();
    let (kalipso, home) = (kalipso.to_str().unwrap(), home.to_str().unwrap());
    let zsh = session(
        "zsh",
        &["-l", "-i"],
        "print -r -- second\nexit\n",
        &[
            ("HOME", home),
            ("ZDOTDIR", kalipso),
            (RUN_VAR, r#"print -r -- "ran ${KALIPSO_RUN-unset}""#),
        ],
    );
    if let Some(out) = zsh {
        assert_eq!(out, "ran unset\nsecond\n", "once, before what's typed");
    }
    let bash = session(
        "bash",
        &["--norc", "-i"],
        "echo second\nexit\n",
        &[
            ("HOME", home),
            ("KALIPSO_PROMPT", BASH),
            ("PROMPT_COMMAND", r#"eval "$KALIPSO_PROMPT""#),
            (RUN_VAR, r#"echo "ran ${KALIPSO_RUN-unset}""#),
        ],
    );
    if let Some(out) = bash {
        assert_eq!(out, "ran unset\nsecond\n", "once, before what's typed");
    }
}

#[test]
fn the_window_says_what_a_shell_was_running_by_the_name_kalipso_cli_reads() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/desktop/kalipso.lua");
    let lua = fs::read_to_string(path).unwrap();
    assert!(lua.contains(&format!("{RESUME_VAR} = tab.program")));
}
