//! Unit tests for `desktop/src/main.rs`, the Kalipso program. Compiled as its `tests` module
//! through the `#[path]` there, so they reach private items.

use super::*;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

/// A fresh folder for one test, removed when it's dropped.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Temp {
        let dir = env::temp_dir().join(format!("kalipso-desktop-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Temp(dir)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn script(path: &Path, body: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Runs the window's host script with `home` as HOME, a PATH without ~/.local/bin, and `shell`.
fn host(home: &Path, shell: &Path) -> String {
    let out = Command::new("/bin/sh")
        .args(["-c", HOST])
        .env_clear()
        .env("HOME", home)
        .env("PATH", "/usr/bin:/bin")
        .env("SHELL", shell)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn the_window_runs_kalipso_cli_from_local_bin_even_off_the_path() {
    let temp = Temp::new("found");
    script(
        &temp.0.join(".local/bin/kalipso-cli"),
        "echo kalipso-cli ran \"$#\"",
    );
    let shell = temp.0.join("shell");
    script(&shell, "echo the shell ran");
    assert_eq!(
        host(&temp.0, &shell),
        "kalipso-cli ran 0\n",
        "with no arguments"
    );
}

#[test]
fn without_kalipso_cli_the_window_says_how_to_install_it_and_opens_a_login_shell() {
    let temp = Temp::new("missing");
    let shell = temp.0.join("shell");
    script(&shell, "echo the shell ran with \"$@\"");
    let out = host(&temp.0, &shell);
    assert_eq!(
        out,
        "kalipso-cli isn't installed. Install it with install-cli.sh from \
         https://github.com/nexow-ai/kalipso\nthe shell ran with -l\n"
    );
}

#[test]
fn the_program_looks_for_wezterm_and_its_config_where_the_bundle_puts_them() {
    let bundle = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/bundle.sh")).unwrap();
    assert!(bundle.contains("cp desktop/kalipso.lua \"$config\""));
    assert!(bundle.contains("config=$resources/config/kalipso.lua"));
    if cfg!(target_os = "linux") {
        // The AppImage is unpacked as `wezterm`, its programs in usr/bin.
        assert!(bundle.contains("mv squashfs-root wezterm"));
        assert!(bundle.contains("cli=$out/wezterm/usr/bin/wezterm"));
        assert_eq!(GUI, "wezterm/usr/bin/wezterm-gui");
        assert_eq!(CONFIG, "config/kalipso.lua");
    }
}
