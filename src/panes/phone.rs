//! The App view's Mobile: an Android phone or emulator through adb, and on a Mac an iPhone
//! simulator (experimental, untested). Its screen is drawn from screenshots; taps, swipes, keys
//! and typing go back.

use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use image::imageops::FilterType;
use image::{DynamicImage, RgbaImage};
use ratatui::Frame;
use ratatui::layout::Rect;
use serde_json::{Value, json};

use crate::app::Event;
use crate::panes::browser::on_picture;
use crate::panes::media::{self, Latest, Shown};
use crate::panes::view::{Ask, Button, Live, Tool, Toolbar, apart, next_id, plain, say};
use crate::project::lsp::find_program;

pub const ANDROID_STUDIO: &str = "https://developer.android.com/studio";
/// How long an emulator may take to start.
const BOOT: Duration = Duration::from_secs(300);
/// A press that moves less than this share of the screen is a tap, not a swipe.
const TAP: f64 = 0.02;

/// The phones there are to show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Devices {
    pub sdk: Option<PathBuf>,
    /// Those adb sees, by serial, with a name.
    pub running: Vec<(String, String)>,
    /// The emulators not running, by name.
    pub emulators: Vec<String>,
    /// The iPhone simulators booted, by id, with a name.
    pub simulators: Vec<(String, String)>,
}

/// The Android SDK's folder, where adb is.
pub fn sdk() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let from_env = ["ANDROID_HOME", "ANDROID_SDK_ROOT"]
        .iter()
        .filter_map(|key| std::env::var_os(key).map(PathBuf::from));
    let usual = [home.join("Android/Sdk"), home.join("Library/Android/sdk")];
    (from_env.chain(usual)).find(|dir| dir.join("platform-tools/adb").is_file())
}

fn adb(sdk: Option<&Path>) -> Option<PathBuf> {
    let found = sdk.map(|sdk| sdk.join("platform-tools/adb"));
    found
        .filter(|adb| adb.is_file())
        .or_else(|| find_program("adb"))
}

/// The serials of the phones `adb devices` lists ready.
pub fn serials_in(out: &str) -> Vec<String> {
    (out.lines().skip(1))
        .filter_map(|line| line.split_once('\t'))
        .filter(|(_, state)| state.trim() == "device")
        .map(|(serial, _)| serial.to_owned())
        .collect()
}

/// The emulators `emulator -list-avds` lists, without its notes.
pub fn emulators_in(out: &str) -> Vec<String> {
    (out.lines().map(str::trim))
        .filter(|line| !line.is_empty() && !line.contains(['|', ' ']))
        .map(str::to_owned)
        .collect()
}

/// The booted simulators in `xcrun simctl list devices booted -j`'s JSON.
pub fn simulators_in(out: &str) -> Vec<(String, String)> {
    let list: Value = serde_json::from_str(out).unwrap_or_default();
    let runtimes = list["devices"].as_object().into_iter().flatten();
    (runtimes.flat_map(|(_, devices)| devices.as_array().into_iter().flatten()))
        .filter(|device| device["state"] == "Booted")
        .filter_map(|device| {
            let text = |key: &str| device[key].as_str().map(plain);
            Some((text("udid")?, text("name")?))
        })
        .collect()
}

fn output(program: &Path, args: &[&str]) -> String {
    let out = Command::new(program)
        .args(args)
        .stderr(Stdio::null())
        .output();
    out.map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_default()
}

/// Looks for phones on a thread, which sends `Event::Devices`. Not in tests.
pub fn list(tx: SyncSender<Event>) {
    if cfg!(test) {
        return;
    }
    thread::spawn(move || {
        let sdk = sdk();
        let mut devices = Devices {
            sdk: sdk.clone(),
            ..Devices::default()
        };
        if let Some(adb) = adb(sdk.as_deref()) {
            for serial in serials_in(&output(&adb, &["devices"])) {
                let ask = |args: &[&str]| {
                    let args = [&["-s", serial.as_str()][..], args].concat();
                    let out = output(&adb, &args);
                    plain(out.lines().next().unwrap_or_default())
                };
                let name = match serial.starts_with("emulator-") {
                    true => ask(&["emu", "avd", "name"]),
                    false => ask(&["shell", "getprop", "ro.product.model"]),
                };
                let name = if name.is_empty() {
                    serial.clone()
                } else {
                    name
                };
                devices.running.push((serial, name));
            }
        }
        if let Some(emulator) = sdk.map(|sdk| sdk.join("emulator/emulator")) {
            let running: Vec<&String> = devices.running.iter().map(|(_, name)| name).collect();
            devices.emulators = (emulators_in(&output(&emulator, &["-list-avds"])).into_iter())
                .filter(|name| !running.contains(&name))
                .collect();
        }
        if cfg!(target_os = "macos") {
            let xcrun = Path::new("/usr/bin/xcrun");
            let list = output(xcrun, &["simctl", "list", "devices", "booted", "-j"]);
            devices.simulators = simulators_in(&list);
        }
        let _ = tx.send(Event::Devices(devices));
    });
}

/// The picture in `screencap`'s raw output: its width and height, then a header's fields, then
/// RGBA pixels.
pub fn screencap(raw: &[u8]) -> Option<RgbaImage> {
    let word = |at: usize| Some(u32::from_le_bytes(raw.get(at..at + 4)?.try_into().ok()?));
    let (width, height) = (word(0)?, word(4)?);
    let pixels = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    // 12 bytes of header before Android 9, 16 since.
    let header = raw
        .len()
        .checked_sub(pixels)
        .filter(|&header| header == 12 || header == 16)?;
    RgbaImage::from_raw(width, height, raw[header..].to_vec())
}

/// The typing of `text`, as `adb shell input text` takes it, or `None` for what it can't type.
pub fn input_text(text: &str) -> Option<String> {
    if !text.chars().all(|c| c.is_ascii_graphic() || c == ' ') || text.is_empty() {
        return None;
    }
    // Its own word for a space, in quotes for the phone's shell.
    let text = text.replace(' ', "%s").replace('\'', r"'\''");
    Some(format!("input text '{text}'"))
}

/// Android's key code for a key, as `input keyevent` takes it.
pub fn key_code(code: KeyCode) -> Option<u32> {
    Some(match code {
        KeyCode::Esc => 4,
        KeyCode::Up => 19,
        KeyCode::Down => 20,
        KeyCode::Left => 21,
        KeyCode::Right => 22,
        KeyCode::Tab => 61,
        KeyCode::Enter => 66,
        KeyCode::Backspace => 67,
        KeyCode::PageUp => 92,
        KeyCode::PageDown => 93,
        KeyCode::Delete => 112,
        KeyCode::Home => 122,
        KeyCode::End => 123,
        _ => return None,
    })
}

/// What the thread taking its pictures shares.
struct Shared {
    latest: Latest,
    /// Its screen's size in pixels.
    size: Mutex<(u32, u32)>,
    /// The room for its picture, in pixels.
    room: Mutex<(u32, u32)>,
    showing: AtomicBool,
    stop: AtomicBool,
}

pub struct Phone {
    id: u64,
    pub name: String,
    serial: String,
    ios: bool,
    adb: PathBuf,
    /// The emulator it started, to end with it.
    emulator: Option<Child>,
    shared: Arc<Shared>,
    /// `adb shell`, which takes `input` commands one per line.
    shell: Option<(Child, ChildStdin)>,
    /// What's happening while there's no picture yet.
    status: String,
    shown: Option<Shown>,
    at: Rect,
    picture: (u32, u32),
    /// Where a press went down on the screen, as shares of it, and when.
    down: Option<((f64, f64), Instant)>,
    asks: VecDeque<Ask>,
}

impl Phone {
    /// Shows the Android phone `serial`, or the emulator `avd`, which it starts first, or the
    /// iPhone simulator `simulator`.
    pub fn start(target: Target, tx: SyncSender<Event>) -> Result<Phone, String> {
        let sdk = sdk();
        let adb = match (&target, adb(sdk.as_deref())) {
            (Target::Simulator(..), _) => PathBuf::from("/usr/bin/xcrun"),
            (_, Some(adb)) => adb,
            (_, None) => return Err("Mobile needs the Android SDK's adb".into()),
        };
        let id = next_id();
        let shared = Arc::new(Shared {
            latest: Latest::default(),
            size: Mutex::new((0, 0)),
            room: Mutex::new((0, 0)),
            showing: AtomicBool::new(true),
            stop: AtomicBool::new(false),
        });
        let (serial, name, ios, emulator, status) = match target {
            Target::Device(serial, name) => (serial, name, false, None, "Connecting…"),
            Target::Simulator(id, name) => (id, name, true, None, "Connecting…"),
            Target::Emulator(avd, used) => {
                let sdk = sdk.ok_or("No Android SDK")?;
                let port = (5554..5682)
                    .step_by(2)
                    .find(|port| !used.contains(&format!("emulator-{port}")))
                    .ok_or("No free emulator port")?;
                let child = apart(&sdk.join("emulator/emulator"))
                    .args(["-avd", &avd, "-port", &port.to_string()])
                    .args(["-no-window", "-no-audio", "-no-boot-anim"])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .map_err(|err| format!("Can't start the emulator: {err}"))?;
                let serial = format!("emulator-{port}");
                (serial, avd, false, Some(child), "Starting the emulator…")
            }
        };
        let phone = Phone {
            id,
            name,
            serial: serial.clone(),
            ios,
            adb: adb.clone(),
            emulator,
            shared: Arc::clone(&shared),
            shell: None,
            status: status.to_owned(),
            shown: None,
            at: Rect::default(),
            picture: (0, 0),
            down: None,
            asks: VecDeque::new(),
        };
        let booting = phone.emulator.is_some();
        thread::spawn(move || {
            let say = |message: Value| tx.send(Event::Live { id, message }).is_ok();
            if booting && !boot(&adb, &serial, &shared, &say) {
                say(json!({"ended": "The emulator didn't start"}));
                return;
            }
            say(json!({"ready": true}));
            take_pictures(&adb, &serial, ios, &shared, &tx, id);
        });
        Ok(phone)
    }

    /// Runs `line` on the phone, through its shell.
    fn input(&mut self, line: &str) {
        if self.ios {
            return self.ios_input(line);
        }
        if let Some((_, stdin)) = &mut self.shell
            && stdin.write_all(format!("{line}\n").as_bytes()).is_err()
        {
            self.shell = None;
        }
    }

    /// Taps on a simulator, with idb, at the point `input tap x y` names in pixels.
    // ponytail: taps only, at 3 pixels a point, as most iPhones have; ask idb for the scale and
    // add swipes and typing once someone can test this on a Mac.
    fn ios_input(&mut self, line: &str) {
        let Some(idb) = find_program("idb") else {
            let note =
                "Taps on a simulator need idb: brew install idb-companion, pip install fb-idb";
            return self.asks.push_back(Ask::Message(note.into()));
        };
        let mut words = line.split(' ');
        if let (Some("input"), Some("tap"), Some(x), Some(y)) =
            (words.next(), words.next(), words.next(), words.next())
        {
            let point = |n: &str| (n.parse::<u32>().unwrap_or(0) / 3).to_string();
            let _ = Command::new(idb)
                .args(["ui", "tap", &point(x), &point(y), "--udid", &self.serial])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map(|mut child| thread::spawn(move || child.wait()));
        }
    }

    /// Where on the screen `at`, in the window's pixels, is, as shares of its width and height.
    fn share(&self, at: (f64, f64)) -> Option<(f64, f64)> {
        on_picture(at, self.at, self.picture, media::cell_size())
    }

    fn pixel(&self, (x, y): (f64, f64)) -> (u32, u32) {
        let (width, height) = *self.shared.size.lock().unwrap();
        let side = |share: f64, of: u32| (share.clamp(0.0, 1.0) * f64::from(of)) as u32;
        (side(x, width), side(y, height))
    }

    fn type_text(&mut self, text: &str) {
        match input_text(text) {
            Some(line) => self.input(&line),
            None => {
                let note = "Only plain letters, digits and signs can be typed on the phone";
                self.asks.push_back(Ask::Message(note.into()));
            }
        }
    }
}

/// Which phone to show.
pub enum Target {
    Device(String, String),
    /// An emulator to start, and the serials in use.
    Emulator(String, Vec<String>),
    Simulator(String, String),
}

/// Waits for the emulator `serial` to finish starting. Returns whether it did.
fn boot(adb: &Path, serial: &str, shared: &Shared, say: &dyn Fn(Value) -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < BOOT && !shared.stop.load(Ordering::Relaxed) {
        let booted = output(
            adb,
            &["-s", serial, "shell", "getprop", "sys.boot_completed"],
        );
        if booted.trim() == "1" {
            return true;
        }
        let seconds = start.elapsed().as_secs();
        if !say(json!({"status": format!("Starting the emulator… {seconds} s")})) {
            return false;
        }
        thread::sleep(Duration::from_secs(1));
    }
    false
}

/// Takes screenshots while the phone shows, fitted to its room, into `shared.latest`.
fn take_pictures(
    adb: &Path,
    serial: &str,
    ios: bool,
    shared: &Shared,
    tx: &SyncSender<Event>,
    id: u64,
) {
    let mut before = Vec::new();
    let mut failures = 0;
    let file = std::env::temp_dir().join(format!("kalipso-{}-{id}.jpg", std::process::id()));
    while !shared.stop.load(Ordering::Relaxed) {
        if !shared.showing.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(200));
            continue;
        }
        let raw = match ios {
            true => {
                let file = file.to_string_lossy();
                let args = ["simctl", "io", serial, "screenshot", "--type=jpeg", &file];
                let taken = Command::new(adb).args(args).stdout(Stdio::null()).status();
                taken.ok().and_then(|_| std::fs::read(&*file).ok())
            }
            false => Command::new(adb)
                .args(["-s", serial, "exec-out", "screencap"])
                .stderr(Stdio::null())
                .output()
                .ok()
                .map(|out| out.stdout),
        };
        let raw = raw.unwrap_or_default();
        if raw == before {
            thread::sleep(Duration::from_millis(150));
            continue;
        }
        let picture = match ios {
            true => image::load_from_memory(&raw).ok().map(|it| it.into_rgba8()),
            false => screencap(&raw),
        };
        let Some(picture) = picture else {
            failures += 1;
            if failures == 10 {
                let message = json!({"ended": "The phone stopped answering"});
                let _ = tx.send(Event::Live { id, message });
                break;
            }
            thread::sleep(Duration::from_millis(500));
            continue;
        };
        failures = 0;
        before = raw;
        *shared.size.lock().unwrap() = picture.dimensions();
        let room = *shared.room.lock().unwrap();
        let fitted = match room.0 > 1 && room.1 > 1 {
            true => DynamicImage::ImageRgba8(picture).resize(room.0, room.1, FilterType::Triangle),
            false => DynamicImage::ImageRgba8(picture),
        };
        *shared.latest.lock().unwrap() = Some(fitted.into_rgb8());
        if tx.try_send(Event::Frame).is_err() && tx.send(Event::Frame).is_err() {
            break;
        }
    }
    let _ = std::fs::remove_file(file);
}

impl Live for Phone {
    fn toolbar(&self, _wide: bool) -> Toolbar {
        let mut left = vec![Tool::new("Back", Button::Back, false)];
        if !self.ios {
            left.push(Tool::new("Home", Button::Home, false));
            left.push(Tool::new("Apps", Button::Recents, false));
        }
        Toolbar {
            left,
            middle: Tool::new(self.name.clone(), Button::Address, false),
            right: Vec::new(),
        }
    }

    fn press(&mut self, button: Button) {
        let code = match button {
            Button::Back => 4,
            Button::Home => 3,
            Button::Recents => 187,
            _ => return,
        };
        self.input(&format!("input keyevent {code}"));
    }

    fn draw(&mut self, frame: &mut Frame, area: Rect, _focused: bool, still: bool) {
        self.shared.showing.store(true, Ordering::Relaxed);
        *self.shared.room.lock().unwrap() = media::pixels(area);
        if !still {
            let latest = self.shared.latest.lock().unwrap().take();
            if let Some(picture) = latest {
                self.picture = picture.dimensions();
                self.shown = Some(Shown::new(DynamicImage::ImageRgb8(picture), String::new()));
            }
        }
        match &mut self.shown {
            Some(shown) => self.at = media::draw_picture(frame, area, shown),
            None => say(frame, area, &self.status),
        }
    }

    fn key(&mut self, key: KeyEvent, clipboard: &str) {
        let plain = !key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        match key.code {
            KeyCode::Char('v') if key.modifiers == KeyModifiers::CONTROL => {
                self.type_text(&clipboard.replace('\n', " "));
            }
            KeyCode::Char(c) if plain => self.type_text(&c.to_string()),
            code => {
                if let Some(code) = key_code(code) {
                    self.input(&format!("input keyevent {code}"));
                }
            }
        }
    }

    fn mouse(&mut self, mouse: MouseEvent, at: (f64, f64)) {
        let Some(share) = self.share(at) else {
            return;
        };
        let on = (0.0..1.0).contains(&share.0) && (0.0..1.0).contains(&share.1);
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) if on => {
                self.down = Some((share, Instant::now()));
            }
            MouseEventKind::Down(MouseButton::Right) if on => self.press(Button::Back),
            MouseEventKind::Up(MouseButton::Left) => {
                let Some((from, when)) = self.down.take() else {
                    return;
                };
                let (x, y) = self.pixel(from);
                let moved = (share.0 - from.0).hypot(share.1 - from.1);
                if moved < TAP {
                    return self.input(&format!("input tap {x} {y}"));
                }
                let (to_x, to_y) = self.pixel(share);
                let took = when.elapsed().as_millis().clamp(100, 2000);
                self.input(&format!("input swipe {x} {y} {to_x} {to_y} {took}"));
            }
            // The wheel scrolls as a short swipe does.
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown if on => {
                let (x, y) = self.pixel(share);
                let step = self.pixel((0.0, 0.15)).1;
                let to = match mouse.kind {
                    MouseEventKind::ScrollUp => y.saturating_add(step),
                    _ => y.saturating_sub(step),
                };
                self.input(&format!("input swipe {x} {y} {x} {to} 120"));
            }
            _ => {}
        }
    }

    fn paste(&mut self, text: &str) {
        self.type_text(&text.replace(['\n', '\r'], " "));
    }

    fn hide(&mut self) {
        self.shared.showing.store(false, Ordering::Relaxed);
    }

    fn next_ask(&mut self) -> Option<Ask> {
        self.asks.pop_front()
    }

    fn answer(&mut self, _: Option<&str>) {}

    fn on_message(&mut self, id: u64, message: &Value) {
        if id != self.id {
            return;
        }
        if let Some(status) = message["status"].as_str() {
            self.status = status.to_owned();
        }
        if let Some(why) = message["ended"].as_str() {
            self.asks.push_back(Ask::Ended(why.to_owned()));
        }
        if message["ready"] == true && !self.ios {
            self.status = "Taking the first picture…".into();
            let shell = Command::new(&self.adb)
                .args(["-s", &self.serial, "shell"])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            if let Ok(mut child) = shell
                && let Some(stdin) = child.stdin.take()
            {
                self.shell = Some((child, stdin));
            }
        }
    }

    fn shows_picture(&self) -> bool {
        self.shown.is_some()
    }
}

impl Drop for Phone {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some((mut child, _)) = self.shell.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        // Only an emulator it started ends with it.
        let Some(mut emulator) = self.emulator.take() else {
            return;
        };
        // Asked here, as Kalipso may be quitting: the emulator then ends by itself. Only the
        // wait for it, to kill it if it doesn't, is left to a thread.
        let _ = Command::new(&self.adb)
            .args(["-s", &self.serial, "emu", "kill"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        thread::spawn(move || {
            for _ in 0..100 {
                if !matches!(emulator.try_wait(), Ok(None)) {
                    return;
                }
                thread::sleep(Duration::from_millis(100));
            }
            let _ = emulator.kill();
            let _ = emulator.wait();
        });
    }
}

#[cfg(test)]
#[path = "../../tests/unit/phone.rs"]
mod tests;
