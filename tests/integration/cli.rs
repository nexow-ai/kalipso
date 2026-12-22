//! What kalipso-cli says before it takes over the terminal.

use std::process::{Command, Stdio};

use crate::support::Sandbox;

fn run(args: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_kalipso-cli"))
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    (
        out.status.code().unwrap(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn a_missing_folder_or_a_file_gets_the_usage() {
    let sandbox = Sandbox::new("usage");
    let file = sandbox.project.join("file.txt");
    std::fs::write(&file, "x").unwrap();
    for arg in ["/no/such/folder", file.to_str().unwrap()] {
        let (code, stderr) = run(&[arg]);
        assert_eq!(code, 2, "{arg}");
        assert_eq!(stderr, "usage: kalipso-cli [directory]\n", "{arg}");
    }
}

#[test]
fn it_refuses_to_run_without_a_terminal() {
    let sandbox = Sandbox::new("no-tty");
    let (code, stderr) = run(&[sandbox.project.to_str().unwrap()]);
    assert_eq!(code, 2);
    assert_eq!(stderr, "kalipso-cli must run in a terminal\n");
}

/// Runs `kalipso-cli --shell` as the Kalipso window's shells do, with `shell` as SHELL and
/// `input` typed into it.
fn login_shell(sandbox: &Sandbox, shell: &str, input: &str) -> std::process::Output {
    use std::io::Write;
    let mut child = Command::new(env!("CARGO_BIN_EXE_kalipso-cli"))
        .arg("--shell")
        .env_clear()
        .env("HOME", &sandbox.home)
        .env("XDG_CONFIG_HOME", sandbox.dir.join("config"))
        .env("PATH", "/usr/bin:/bin")
        .env("SHELL", shell)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn the_window_s_shells_start_as_a_login_shell_with_the_branch_in_the_prompt() {
    let sandbox = Sandbox::new("login");
    let bash = ["/bin/bash", "/usr/bin/bash"]
        .into_iter()
        .find(|b| std::path::Path::new(b).exists());
    let Some(bash) = bash else {
        return; // No bash to try it with.
    };
    let out = login_shell(
        &sandbox,
        bash,
        "shopt -q login_shell && echo login\necho \"$PROMPT_COMMAND\"\n",
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{out:?}");
    assert!(stdout.contains("login\n"), "a login shell: {stdout}");
    assert!(
        stdout.contains("eval \"$KALIPSO_PROMPT\""),
        "the prompt is hooked: {stdout}"
    );
}
