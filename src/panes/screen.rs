//! The App view's Desktop: a command of the project's, run in a terminal inside the tab, which
//! shows a CLI program as it is. On Linux, with Xvfb, xdotool and ffmpeg installed, it also gets a
//! hidden display of its own: once a window opens there, the tab shows it and passes the mouse and
//! the keys on.

use std::collections::VecDeque;
use std::fs;
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::thread;
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use image::DynamicImage;
use portable_pty::CommandBuilder;
use ratatui::Frame;
use ratatui::layout::Rect;
use serde_json::{Value, json};

use crate::app::Event;
use crate::panes::browser::on_picture;
use crate::panes::media::{self, Latest, Shown};
use crate::panes::term::{self, Kind, Term};
use crate::panes::view::{Ask, Button, Live, Tool, Toolbar, next_id, say};
use crate::project::lsp::find_program;

/// What shows windows: a display, its input, and its pictures.
pub const WINDOW_TOOLS: [&str; 3] = ["Xvfb", "xdotool", "ffmpeg"];
pub const WINDOWS_NEED: &str = "Windows show here with Xvfb, xdotool and ffmpeg";
/// Pictures a second of a window.
const FPS: u32 = 15;
/// The ids of windows programs make start here. Lower ones are the display's own, as its root.
const CLIENT_IDS: u64 = 0x20_0000;

/// Whether windows can show: on Linux, with its tools installed. Never in tests, which start a
/// display only to test it.
pub fn shows_windows() -> bool {
    !cfg!(test) && can_show_windows()
}

pub fn can_show_windows() -> bool {
    cfg!(target_os = "linux") && WINDOW_TOOLS.iter().all(|tool| find_program(tool).is_some())
}

/// A hidden display, with what draws and drives its windows.
struct Display {
    xvfb: Child,
    name: String,
    /// The file with its access cookie, which only this user can read.
    auth: PathBuf,
    size: (u32, u32),
    /// Its windows, from a thread that looks every half second.
    windows: Vec<u64>,
    looking: Arc<AtomicBool>,
    xdotool: Option<(Child, ChildStdin)>,
    grab: Option<Child>,
    latest: Latest,
    /// Whether the first window was made as big as the display.
    stretched: bool,
    /// Where it said its number, kept open: the newline comes in a write of its own after the
    /// number, and Xvfb quits if that finds no reader.
    _said: io::PipeReader,
}

impl Display {
    /// Starts one `size` pixels big.
    fn start(size: (u32, u32), id: u64) -> io::Result<Display> {
        let auth = std::env::temp_dir().join(format!("kalipso-{}-{id}.xauth", std::process::id()));
        let mut cookie = [0u8; 16];
        fs::File::open("/dev/urandom")?.read_exact(&mut cookie)?;
        fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&auth)?
            .write_all(&xauth_entry(&cookie))?;
        let (mut said, tell) = io::pipe()?;
        let fd = tell.as_raw_fd();
        let mut command = Command::new("Xvfb");
        command
            .args(["-displayfd", &fd.to_string(), "-screen", "0"])
            .arg(format!("{}x{}x24", size.0, size.1))
            // Without -noreset it restarts whenever its last program leaves, as the window
            // watcher's xdotool does each time, and turns away whatever connects meanwhile.
            .args(["-noreset", "-nolisten", "tcp", "-auth"])
            .arg(&auth)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // SAFETY: only fcntl, which may be called between fork and exec.
        unsafe {
            command.pre_exec(move || {
                // Kept open past exec, for it to write its display's number to.
                match libc::fcntl(fd, libc::F_SETFD, 0) {
                    -1 => Err(io::Error::last_os_error()),
                    _ => Ok(()),
                }
            });
        }
        let mut xvfb = command.spawn()?;
        drop(tell);
        // ponytail: waits for it on the UI thread, which takes ~0.15 s; move to a thread if a slow
        // machine makes that felt.
        let mut ready = libc::pollfd {
            fd: said.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one valid pollfd.
        let number = match unsafe { libc::poll(&mut ready, 1, 5000) } {
            1 => {
                let mut text = [0u8; 16];
                let read = said.read(&mut text)?;
                String::from_utf8_lossy(&text[..read]).trim().to_owned()
            }
            _ => String::new(),
        };
        if number.is_empty() {
            let _ = xvfb.kill();
            let _ = xvfb.wait();
            let _ = fs::remove_file(&auth);
            return Err(io::Error::other("Xvfb didn't start"));
        }
        Ok(Display {
            xvfb,
            name: format!(":{number}"),
            auth,
            size,
            windows: Vec::new(),
            looking: Arc::new(AtomicBool::new(true)),
            xdotool: None,
            grab: None,
            latest: Latest::default(),
            stretched: false,
            _said: said,
        })
    }

    /// `command` with this display, and not the user's.
    fn on<'a>(&self, command: &'a mut Command) -> &'a mut Command {
        command
            .env("DISPLAY", &self.name)
            .env("XAUTHORITY", &self.auth)
            .env_remove("WAYLAND_DISPLAY")
    }

    /// Has a thread tell, as `Event::Live`, which windows it has when that changes.
    fn watch(&self, id: u64, tx: SyncSender<Event>) {
        let mut search = Command::new("xdotool");
        let args = ["search", "--onlyvisible", "--maxdepth", "1", "--name", ".*"];
        self.on(&mut search).args(args).stderr(Stdio::null());
        let looking = Arc::clone(&self.looking);
        thread::spawn(move || {
            let mut before = Vec::new();
            while looking.load(Ordering::Relaxed) {
                let found = search.output().map(|out| windows_in(&out.stdout));
                if let Ok(windows) = found
                    && windows != before
                {
                    let message = json!({ "windows": windows });
                    if tx.send(Event::Live { id, message }).is_err() {
                        return;
                    }
                    before = windows;
                }
                thread::sleep(Duration::from_millis(500));
            }
        });
    }

    /// Tells xdotool `line`, which it does at once, starting it first.
    fn tell(&mut self, line: &str) {
        if self.xdotool.is_none() {
            let mut command = Command::new("xdotool");
            self.on(&mut command).arg("-").stdin(Stdio::piped());
            let child = command.stdout(Stdio::null()).stderr(Stdio::null()).spawn();
            if let Ok(mut child) = child
                && let Some(stdin) = child.stdin.take()
            {
                self.xdotool = Some((child, stdin));
            }
        }
        if let Some((_, stdin)) = &mut self.xdotool
            && stdin.write_all(format!("{line}\n").as_bytes()).is_err()
        {
            self.xdotool = None;
        }
    }

    /// Has ffmpeg take its pictures, `room` pixels big, while it's shown.
    fn grab(&mut self, room: (u32, u32), tx: &SyncSender<Event>) {
        if self.grab.is_some() || room.0 < 2 || room.1 < 2 {
            return;
        }
        let (width, height) = fit_size(self.size, room);
        let mut command = Command::new("ffmpeg");
        self.on(&mut command)
            .args(["-loglevel", "error", "-f", "x11grab", "-draw_mouse", "0"])
            .args(["-framerate", &FPS.to_string(), "-video_size"])
            .arg(format!("{}x{}", self.size.0, self.size.1))
            .args(["-i", &self.name, "-vf"])
            .arg(format!("scale={width}:{height}"))
            .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let Ok(mut child) = command.spawn() else {
            return;
        };
        if let Some(out) = child.stdout.take() {
            let latest = Arc::clone(&self.latest);
            media::read_frames(out, (width, height), latest, Some(tx.clone()), true);
        }
        self.grab = Some(child);
    }

    fn stop_grab(&mut self) {
        if let Some(mut grab) = self.grab.take() {
            let _ = grab.kill();
            let _ = grab.wait();
        }
    }
}

impl Drop for Display {
    fn drop(&mut self) {
        self.looking.store(false, Ordering::Relaxed);
        self.stop_grab();
        if let Some((mut child, _)) = self.xdotool.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        // Asked to end first, for it to take its socket away, which a kill would leave behind.
        // SAFETY: a signal to its own child, not reaped yet.
        unsafe { libc::kill(self.xvfb.id() as libc::pid_t, libc::SIGTERM) };
        for _ in 0..50 {
            if !matches!(self.xvfb.try_wait(), Ok(None)) {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let _ = self.xvfb.kill();
        let _ = self.xvfb.wait();
        let _ = fs::remove_file(&self.auth);
    }
}

/// An `.Xauthority` entry giving `cookie` for any display, as Xvfb picks its own number.
pub fn xauth_entry(cookie: &[u8]) -> Vec<u8> {
    let field = |bytes: &[u8]| [&(bytes.len() as u16).to_be_bytes()[..], bytes].concat();
    // FamilyWild, no address, no display number.
    [
        &0xffff_u16.to_be_bytes()[..],
        &field(b""),
        &field(b""),
        &field(b"MIT-MAGIC-COOKIE-1"),
        &field(cookie),
    ]
    .concat()
}

/// The windows programs made, from `xdotool search`'s ids.
pub fn windows_in(out: &[u8]) -> Vec<u64> {
    (String::from_utf8_lossy(out).split_whitespace())
        .filter_map(|id| id.parse().ok())
        .filter(|&id| id >= CLIENT_IDS)
        .collect()
}

/// The display's size for a picture `room` pixels big: as wide as that but at least 1024, for
/// programs made for a desktop, in the same shape.
pub fn display_size(room: (u32, u32)) -> (u32, u32) {
    if room.0 < 2 || room.1 < 2 {
        return (1280, 800);
    }
    let width = room.0.max(1024);
    let height = u64::from(width) * u64::from(room.1) / u64::from(room.0);
    (width & !1, (height as u32).clamp(240, 4096) & !1)
}

/// `size` made to fit in `room`, in the same shape, never larger.
pub fn fit_size(size: (u32, u32), room: (u32, u32)) -> (u32, u32) {
    let scale = (f64::from(room.0) / f64::from(size.0))
        .min(f64::from(room.1) / f64::from(size.1))
        .min(1.0);
    let side = |n: u32| ((f64::from(n) * scale) as u32).max(2) & !1;
    (side(size.0), side(size.1))
}

/// What xdotool is told for a key, with its modifiers, as `key ctrl+shift+Tab`.
pub fn xdotool_key(key: KeyEvent) -> Option<String> {
    let modifiers = key.modifiers;
    let name = match key.code {
        // By its code point, which needs no quoting and types any letter.
        KeyCode::Char(c) if !modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) => {
            return Some(format!("key U{:04X}", c as u32));
        }
        // With Ctrl or Alt, a letter by its name, which a program's shortcuts look for.
        KeyCode::Char(c) if c.is_ascii_alphanumeric() => c.to_ascii_lowercase().to_string(),
        KeyCode::Char(c) => format!("U{:04X}", c as u32),
        KeyCode::Enter => "Return".to_owned(),
        KeyCode::Backspace => "BackSpace".to_owned(),
        KeyCode::Tab | KeyCode::BackTab => "Tab".to_owned(),
        KeyCode::Esc => "Escape".to_owned(),
        KeyCode::Left => "Left".to_owned(),
        KeyCode::Right => "Right".to_owned(),
        KeyCode::Up => "Up".to_owned(),
        KeyCode::Down => "Down".to_owned(),
        KeyCode::Home => "Home".to_owned(),
        KeyCode::End => "End".to_owned(),
        KeyCode::PageUp => "Prior".to_owned(),
        KeyCode::PageDown => "Next".to_owned(),
        KeyCode::Delete => "Delete".to_owned(),
        KeyCode::Insert => "Insert".to_owned(),
        KeyCode::F(n) => format!("F{n}"),
        _ => return None,
    };
    let shift = modifiers.contains(KeyModifiers::SHIFT)
        || key.code == KeyCode::BackTab
        || matches!(key.code, KeyCode::Char(c) if c.is_ascii_uppercase());
    let mut keys = String::from("key ");
    for (on, word) in [
        (modifiers.contains(KeyModifiers::CONTROL), "ctrl+"),
        (modifiers.contains(KeyModifiers::ALT), "alt+"),
        (shift, "shift+"),
    ] {
        if on {
            keys += word;
        }
    }
    Some(keys + &name)
}

pub struct Screen {
    pub command: String,
    id: u64,
    term: Term,
    /// Whether it has ended.
    ended: bool,
    display: Option<Display>,
    /// Whether it shows the window rather than the output, while there's one.
    window: bool,
    shown: Option<Shown>,
    /// Where the picture was drawn, and how big it is.
    at: Rect,
    picture: (u32, u32),
    /// The room for a picture, in pixels, on the last draw.
    room: (u32, u32),
    asks: VecDeque<Ask>,
    root: PathBuf,
    tx: SyncSender<Event>,
}

impl Screen {
    /// Runs `command` in `root`, with a display `room` pixels big when windows can show.
    pub fn start(
        command: &str,
        root: &Path,
        room: (u32, u32),
        tx: SyncSender<Event>,
    ) -> Result<Screen, String> {
        Screen::run(command, root, room, tx, shows_windows())
    }

    fn run(
        command: &str,
        root: &Path,
        room: (u32, u32),
        tx: SyncSender<Event>,
        windows: bool,
    ) -> Result<Screen, String> {
        let id = next_id();
        let display = match windows {
            true => Some(Display::start(display_size(room), id).map_err(|err| err.to_string())?),
            false => None,
        };
        // The user's shell, as in a terminal, for the PATH its config sets. Tests run `sh`.
        let shell = match cfg!(test) {
            true => "/bin/sh".to_owned(),
            false => std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_owned()),
        };
        let mut program = CommandBuilder::new(&shell);
        if !cfg!(test) {
            program.args(["-l", "-i"]);
        }
        program.args(["-c", command]);
        program.cwd(root);
        if let Some(display) = &display {
            program.env("DISPLAY", &display.name);
            program.env("XAUTHORITY", &display.auth);
            program.env_remove("WAYLAND_DISPLAY");
            // Toolkits that would rather use Wayland use this display.
            for (key, value) in [
                ("GDK_BACKEND", "x11"),
                ("QT_QPA_PLATFORM", "xcb"),
                ("SDL_VIDEODRIVER", "x11"),
                ("MOZ_ENABLE_WAYLAND", "0"),
                ("ELECTRON_OZONE_PLATFORM_HINT", "x11"),
            ] {
                program.env(key, value);
            }
            display.watch(id, tx.clone());
        }
        let term = term::spawn(program, Kind::Shell, 0, (24, 80), tx.clone())?;
        Ok(Screen {
            command: command.to_owned(),
            id,
            term,
            ended: false,
            display,
            window: false,
            shown: None,
            at: Rect::default(),
            picture: (0, 0),
            room,
            asks: VecDeque::new(),
            root: root.to_owned(),
            tx,
        })
    }

    /// The id of its terminal's output, `Event::PtyOutput`'s.
    pub fn term_id(&self) -> u64 {
        self.term.id()
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        self.term.feed(bytes);
    }

    /// The program ended: its output stays, with a button to run it again.
    pub fn on_exit(&mut self) {
        self.term.reap();
        self.ended = true;
        self.window = false;
        self.display = None;
    }

    #[cfg(test)]
    pub fn contents(&self) -> String {
        self.term.contents()
    }

    fn has_window(&self) -> bool {
        self.display
            .as_ref()
            .is_some_and(|it| !it.windows.is_empty())
    }

    /// Where on the display `at`, in the window's pixels, is, if on its picture.
    fn point(&self, at: (f64, f64)) -> Option<(u32, u32)> {
        let size = self.display.as_ref()?.size;
        let (x, y) = on_picture(at, self.at, self.picture, media::cell_size())?;
        let inside = (0.0..1.0).contains(&x) && (0.0..1.0).contains(&y);
        inside.then(|| {
            (
                (x * f64::from(size.0)) as u32,
                (y * f64::from(size.1)) as u32,
            )
        })
    }

    fn tell(&mut self, line: &str) {
        if let Some(display) = &mut self.display {
            display.tell(line);
        }
    }
}

impl Live for Screen {
    fn toolbar(&self, _wide: bool) -> Toolbar {
        let mut left = Vec::new();
        if self.ended {
            left.push(Tool::new("Run again", Button::Again, false));
        }
        let mut right = Vec::new();
        if self.has_window() {
            right.push(Tool::new("Window", Button::Window, self.window));
            right.push(Tool::new("Output", Button::Output, !self.window));
        }
        Toolbar {
            left,
            middle: Tool::new(self.command.clone(), Button::Address, false),
            right,
        }
    }

    fn press(&mut self, button: Button) {
        match button {
            Button::Window => self.window = self.has_window(),
            Button::Output => self.window = false,
            Button::Address => self.asks.push_back(Ask::Command(self.command.clone())),
            Button::Again => {
                let windows = shows_windows();
                let again = Screen::run(
                    &self.command,
                    &self.root,
                    self.room,
                    self.tx.clone(),
                    windows,
                );
                match again {
                    Ok(again) => *self = again,
                    Err(err) => self
                        .asks
                        .push_back(Ask::Message(format!("Can't run it: {err}"))),
                }
            }
            _ => {}
        }
    }

    fn draw(&mut self, frame: &mut Frame, area: Rect, focused: bool, still: bool) {
        self.room = media::pixels(area);
        if !(self.window && self.has_window()) {
            self.term.draw(frame, area, focused, false);
            return;
        }
        let room = self.room;
        let tx = self.tx.clone();
        let Some(display) = &mut self.display else {
            return;
        };
        display.grab(room, &tx);
        if !still {
            let latest = display.latest.lock().unwrap().take();
            if let Some(picture) = latest {
                self.picture = picture.dimensions();
                self.shown = Some(Shown::new(DynamicImage::ImageRgb8(picture), String::new()));
            }
        }
        match &mut self.shown {
            Some(shown) => self.at = media::draw_picture(frame, area, shown),
            None => say(frame, area, "Waiting for the window…"),
        }
    }

    fn key(&mut self, key: KeyEvent, clipboard: &str) {
        if !(self.window && self.has_window()) {
            return self.term.on_key(key, &mut false);
        }
        if (key.code, key.modifiers) == (KeyCode::Char('v'), KeyModifiers::CONTROL) {
            return self.paste(clipboard);
        }
        if let Some(line) = xdotool_key(key) {
            self.tell(&line);
        }
    }

    fn mouse(&mut self, mouse: MouseEvent, at: (f64, f64)) {
        if !(self.window && self.has_window()) {
            if let MouseEventKind::ScrollUp | MouseEventKind::ScrollDown = mouse.kind {
                let up = mouse.kind == MouseEventKind::ScrollUp;
                self.term.wheel(up, mouse.column, mouse.row);
            }
            return;
        }
        let Some((x, y)) = self.point(at) else {
            return;
        };
        let button = |button| match button {
            MouseButton::Left => 1,
            MouseButton::Middle => 2,
            MouseButton::Right => 3,
        };
        let line = match mouse.kind {
            MouseEventKind::Down(pressed) => format!("mousedown {}", button(pressed)),
            MouseEventKind::Up(pressed) => format!("mouseup {}", button(pressed)),
            MouseEventKind::ScrollUp => "click 4".to_owned(),
            MouseEventKind::ScrollDown => "click 5".to_owned(),
            _ => String::new(),
        };
        self.tell(&format!("mousemove {x} {y}"));
        if !line.is_empty() {
            self.tell(&line);
        }
    }

    fn paste(&mut self, text: &str) {
        if !(self.window && self.has_window()) {
            return self.term.paste(text);
        }
        for c in text.chars() {
            match c {
                '\n' => self.tell("key Return"),
                '\t' => self.tell("key Tab"),
                c if c.is_control() => {}
                c => self.tell(&format!("key U{:04X}", c as u32)),
            }
        }
    }

    fn hide(&mut self) {
        if let Some(display) = &mut self.display {
            display.stop_grab();
        }
    }

    fn next_ask(&mut self) -> Option<Ask> {
        self.asks.pop_front()
    }

    fn answer(&mut self, _: Option<&str>) {}

    fn on_message(&mut self, id: u64, message: &Value) {
        if id != self.id {
            return;
        }
        let Some(windows) = message["windows"].as_array() else {
            return;
        };
        let windows: Vec<u64> = windows.iter().filter_map(Value::as_u64).collect();
        let first = self
            .display
            .as_ref()
            .is_some_and(|it| it.windows.is_empty());
        let Some(display) = &mut self.display else {
            return;
        };
        display.windows = windows;
        if display.windows.is_empty() {
            self.window = false;
            return display.stop_grab();
        }
        // The first window shows, as big as the display: no window manager would make it so.
        if !display.stretched {
            display.stretched = true;
            let (window, (width, height)) = (display.windows[0], display.size);
            display.tell(&format!("windowsize {window} {width} {height}"));
            display.tell(&format!("windowmove {window} 0 0"));
            display.tell(&format!("windowfocus {window}"));
        }
        if first {
            self.window = true;
        }
    }

    fn shows_picture(&self) -> bool {
        self.window && self.shown.is_some()
    }
}

#[cfg(test)]
#[path = "../../tests/unit/screen.rs"]
mod tests;
