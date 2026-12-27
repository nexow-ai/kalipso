//! The App view's Browser: a Chrome or Chromium without a window, whose page is drawn as pictures
//! and gets the mouse and the keys. It is driven with the DevTools protocol over two pipes, as no
//! other program can reach those: JSON messages, each ended by a zero byte.

use std::cell::Cell;
use std::collections::VecDeque;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::mpsc::{self, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use image::{DynamicImage, ImageFormat, RgbImage};
use ratatui::Frame;
use ratatui::layout::Rect;
use serde_json::{Value, json};

use crate::app::Event;
use crate::panes::media::{self, Shown};
use crate::panes::view::{Ask, Button, Live, Tool, Toolbar, apart, next_id, plain, say};
use crate::project::lsp::find_program;

/// The programs that can be the browser, by name.
const PROGRAMS: [&str; 7] = [
    "google-chrome",
    "google-chrome-stable",
    "chromium",
    "chromium-browser",
    "brave-browser",
    "microsoft-edge",
    "microsoft-edge-stable",
];
/// And on macOS, where they are apps.
const MAC_APPS: [&str; 4] = [
    "Google Chrome",
    "Chromium",
    "Brave Browser",
    "Microsoft Edge",
];
pub const MISSING: &str =
    "The Browser needs Chrome or Chromium: apt install chromium, or brew install --cask chromium";

/// A size a page can have: a name, its width and height in CSS pixels, none for the pane's, and
/// whether it's a touch screen.
type Size = (&'static str, Option<(u32, u32)>, bool);

pub const SIZES: [Size; 4] = [
    ("Fit", None, false),
    ("Phone", Some((390, 844)), true),
    ("Tablet", Some((820, 1180)), true),
    ("Laptop", Some((1440, 900)), false),
];

/// Runs in each page: the list of a `<select>` is drawn in a window of its own, which the pictures
/// leave out, so a press on one asks Kalipso to show the list instead.
// ponytail: not in frames from another site, which are other targets; attach to those if asked.
const SCRIPT: &str = "(() => {
  if (window.__kalipso) return;
  window.__kalipso = true;
  addEventListener('mousedown', event => {
    const select = event.composedPath()[0];
    if (!(select instanceof HTMLSelectElement) || select.multiple || select.size > 1) return;
    event.preventDefault();
    if (select.disabled) return;
    select.focus();
    window.__kalipsoSelect = select;
    const labels = [...select.options].map(option => option.label);
    kalipso(JSON.stringify({ labels, at: select.selectedIndex }));
  }, true);
})()";

/// The newest picture of the page, and the frames to tell the browser were drawn, for it to send
/// more: each one's session and number.
#[derive(Default)]
struct Incoming {
    picture: Option<(String, RgbImage, f64)>,
    drawn: Vec<(String, Value)>,
}

/// What the page waits for an answer to.
enum Pending {
    /// Its `confirm()` or `prompt()`.
    Dialog,
    Select(Vec<String>),
    /// The file field, by its node.
    File(Value),
}

pub struct Browser {
    id: u64,
    child: Option<Child>,
    /// Messages to it. Dropping this closes its pipe, which ends it.
    out: Option<Sender<Value>>,
    incoming: Arc<Mutex<Incoming>>,
    /// The page and the windows it opened, as (target, session): the last is shown.
    pages: Vec<(String, String)>,
    pub address: String,
    /// An index into `SIZES`, and whether it's turned on its side.
    pub size: usize,
    pub turned: bool,
    /// What the shown page was last told of its size, `None` while it isn't sending pictures.
    given: Option<Given>,
    shown: Option<Shown>,
    /// Where its picture was drawn, and how many pixels wide and tall it is.
    at: Rect,
    picture: (u32, u32),
    /// The page's own zoom in that picture: below 1 where a phone's size shows a page laid out
    /// wider, as phones do with pages that don't say their width. The mouse and touches are told
    /// in its pixels. ponytail: not where a double tap zoomed in and panned; ask the page for
    /// `visualViewport.pageLeft`/`pageTop` if that's ever needed.
    zoom: f64,
    /// Whether a button went down on the page and hasn't come up.
    pressed: bool,
    asks: VecDeque<Ask>,
    pending: Option<Pending>,
    root: PathBuf,
    /// The id of the last command sent, and of the one that reads what to copy.
    sent: Cell<u64>,
    copying: Cell<u64>,
}

/// A page's size in CSS pixels, how many of the screen's each takes, and whether it's a touch
/// screen.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Given {
    width: u32,
    height: u32,
    scale: f64,
    touch: bool,
}

/// The size `size` gives a page in `room` pixels: a device's fitted to it, or all of it.
fn given(size: usize, turned: bool, room: (u32, u32), cell_height: u16) -> Given {
    let (_, device, touch) = SIZES[size.min(SIZES.len() - 1)];
    let Some((width, height)) = device else {
        // ponytail: guesses a high-density screen from the font, whose cells are ~20 pixels tall
        // on others; ask the window for its scale if a page comes out too large or small.
        let scale = (f64::from(cell_height) / 20.0).round().max(1.0);
        return Given {
            width: (f64::from(room.0) / scale) as u32,
            height: (f64::from(room.1) / scale) as u32,
            scale,
            touch,
        };
    };
    let (width, height) = if turned {
        (height, width)
    } else {
        (width, height)
    };
    let scale = (f64::from(room.0) / f64::from(width)).min(f64::from(room.1) / f64::from(height));
    Given {
        width,
        height,
        scale,
        touch,
    }
}

/// The address `text` stands for, as typed: a port or `localhost` is this computer's, a file is
/// itself, and another name is a site's.
pub fn address(text: &str, root: &Path) -> String {
    let text = text.trim();
    if text.contains("://") || text.starts_with("about:") || text.starts_with("data:") {
        return text.to_owned();
    }
    if !text.is_empty() && text.trim_start_matches(':').parse::<u16>().is_ok() {
        return format!("http://localhost:{}", text.trim_start_matches(':'));
    }
    let file = root.join(text);
    if !text.is_empty() && file.is_file() {
        return file_address(&file);
    }
    let host = text.split(['/', ':', '?']).next().unwrap_or_default();
    let here =
        host == "localhost" || !host.contains('.') || host.parse::<std::net::Ipv4Addr>().is_ok();
    format!("{}://{text}", if here { "http" } else { "https" })
}

/// A file's address, with what an address can't hold written as `%20`.
pub fn file_address(path: &Path) -> String {
    let path = path.to_string_lossy();
    let safe = |b: u8| b.is_ascii_alphanumeric() || b"/-_.~".contains(&b);
    let escaped: String = (path.bytes())
        .map(|b| match safe(b) {
            true => char::from(b).to_string(),
            false => format!("%{b:02X}"),
        })
        .collect();
    format!("file://{escaped}")
}

/// The browser to use, if one is installed. None in tests, which start one only to test it.
pub fn program() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    installed()
}

fn installed() -> Option<PathBuf> {
    let app = |name: &&str| {
        let path = PathBuf::from(format!("/Applications/{name}.app/Contents/MacOS/{name}"));
        path.is_file().then_some(path)
    };
    (PROGRAMS.iter().find_map(|name| find_program(name))).or_else(|| MAC_APPS.iter().find_map(app))
}

/// `profile`, or while another browser has it open, `profile-2` and so on: two can't share one.
fn free_profile(profile: &Path) -> PathBuf {
    let open = |dir: &Path| {
        // A link to `host-pid`, which stays when a browser is killed.
        let lock = fs::read_link(dir.join("SingletonLock")).ok();
        let lock = lock.and_then(|to| to.to_string_lossy().rsplit('-').next()?.parse().ok());
        // SAFETY: signal 0 only asks whether the process is there.
        lock.is_some_and(|pid: i32| unsafe { libc::kill(pid, 0) } == 0)
    };
    let name = profile.file_name().unwrap_or_default().to_string_lossy();
    let others = (2..).map(|n| profile.with_file_name(format!("{name}-{n}")));
    (std::iter::once(profile.to_owned()).chain(others))
        .find(|dir| !open(dir))
        .expect("some name is free")
}

impl Browser {
    /// Starts `program` on `address`, with what pages keep in `profile`. It sends its messages as
    /// `Event::Live`.
    pub fn start(
        program: &Path,
        profile: &Path,
        root: &Path,
        address: String,
        tx: SyncSender<Event>,
    ) -> io::Result<Browser> {
        let id = next_id();
        let profile = free_profile(profile);
        fs::create_dir_all(&profile)?;
        let (its_in, mut our_out) = io::pipe()?;
        let (our_in, its_out) = io::pipe()?;
        let mut command = apart(program);
        command
            .args(["--headless=new", "--remote-debugging-pipe"])
            .arg(format!("--user-data-dir={}", profile.display()))
            .args(["--no-first-run", "--no-default-browser-check"])
            .args(["--disable-extensions", "about:blank"])
            .current_dir(root)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let (read, write) = (its_in.as_raw_fd(), its_out.as_raw_fd());
        // SAFETY: only fcntl and dup2, which may be called between fork and exec.
        unsafe {
            command.pre_exec(move || {
                // It reads on 3 and writes on 4. Copied above both first, as either pipe can be
                // one of those here.
                let read = libc::fcntl(read, libc::F_DUPFD_CLOEXEC, 10);
                let write = libc::fcntl(write, libc::F_DUPFD_CLOEXEC, 10);
                if read < 0 || write < 0 || libc::dup2(read, 3) < 0 || libc::dup2(write, 4) < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = command.spawn()?;
        drop((its_in, its_out));

        // Written on a thread, so a browser that hangs can't hang Kalipso.
        let (out, queued) = mpsc::channel::<Value>();
        thread::spawn(move || {
            while let Ok(message) = queued.recv() {
                let mut bytes = message.to_string().into_bytes();
                bytes.push(0);
                if our_out.write_all(&bytes).is_err() {
                    break;
                }
            }
        });
        let incoming = Arc::new(Mutex::new(Incoming::default()));
        let pictures = Arc::clone(&incoming);
        thread::spawn(move || {
            let mut reader = BufReader::new(our_in);
            let mut bytes = Vec::new();
            while reader.read_until(0, &mut bytes).is_ok_and(|read| read > 0) {
                bytes.pop();
                let message: Value = serde_json::from_slice(&bytes).unwrap_or_default();
                bytes.clear();
                let event = if message["method"] == "Page.screencastFrame" {
                    keep_picture(&message, &pictures);
                    Event::Frame
                } else {
                    Event::Live { id, message }
                };
                if tx.send(event).is_err() {
                    return;
                }
            }
            let message = Value::Null; // It ended.
            let _ = tx.send(Event::Live { id, message });
        });
        let browser = Browser {
            id,
            child: Some(child),
            out: Some(out),
            incoming,
            pages: Vec::new(),
            address,
            size: 0,
            turned: false,
            given: None,
            shown: None,
            at: Rect::default(),
            picture: (0, 0),
            zoom: 1.0,
            pressed: false,
            asks: VecDeque::new(),
            pending: None,
            root: root.to_owned(),
            sent: Cell::new(0),
            copying: Cell::new(0),
        };
        // Tells of the page it starts with, and of the windows that page opens.
        browser.tell(None, "Target.setDiscoverTargets", json!({"discover": true}));
        Ok(browser)
    }

    /// Sends a command, to a page by its session or else to the browser. Returns its id, which
    /// its answer has: each must have its own.
    fn tell(&self, session: Option<&str>, method: &str, params: Value) -> u64 {
        let id = self.sent.get() + 1;
        self.sent.set(id);
        let mut message = json!({"id": id, "method": method, "params": params});
        if let Some(session) = session {
            message["sessionId"] = json!(session);
        }
        if let Some(out) = &self.out {
            let _ = out.send(message);
        }
        id
    }

    /// The page shown, by its session.
    fn session(&self) -> Option<&str> {
        self.pages.last().map(|(_, session)| session.as_str())
    }

    /// Tells the shown page.
    fn page(&self, method: &str, params: Value) {
        if let Some(session) = self.session() {
            self.tell(Some(session), method, params);
        }
    }

    fn run(&self, script: &str) {
        let params = json!({"expression": script, "userGesture": true});
        self.page("Runtime.evaluate", params);
    }

    pub fn go(&mut self, address: String) {
        self.page("Page.navigate", json!({"url": address}));
        self.address = address; // For a page that hasn't said it's there yet.
    }

    /// What the browser says. `Value::Null` is that it ended.
    fn on_browser(&mut self, id: u64, message: &Value) {
        if id != self.id {
            return; // One closed before.
        }
        let params = &message["params"];
        let text = |value: &Value| value.as_str().map(str::to_owned);
        match message["method"].as_str() {
            None if message.is_null() => {
                self.asks.push_back(Ask::Ended("The browser closed".into()));
            }
            None if message["id"] == self.copying.get() => {
                if let Some(copied) = text(&message["result"]["result"]["value"])
                    && !copied.is_empty()
                {
                    self.asks.push_back(Ask::Copy(copied));
                }
            }
            Some("Target.targetCreated") if params["targetInfo"]["type"] == "page" => {
                let target = &params["targetInfo"]["targetId"];
                let params = json!({"targetId": target, "flatten": true});
                self.tell(None, "Target.attachToTarget", params);
            }
            Some("Target.attachedToTarget") => {
                let target = text(&params["targetInfo"]["targetId"]);
                if let (Some(target), Some(session)) = (target, text(&params["sessionId"])) {
                    self.add_page(target, session);
                }
            }
            Some("Target.targetInfoChanged") => {
                let info = &params["targetInfo"];
                if let Some((target, _)) = self.pages.last()
                    && info["targetId"] == target.as_str()
                    && let Some(url) = text(&info["url"])
                    && !(url.is_empty() || url == "about:blank")
                {
                    self.address = plain(&url);
                }
            }
            Some("Page.frameNavigated" | "Page.navigatedWithinDocument")
                if message["sessionId"].as_str() == self.session() =>
            {
                let frame = &params["frame"];
                let main = (params["frameId"].as_str().or(frame["id"].as_str()))
                    .is_some_and(|id| self.pages.last().is_some_and(|(target, _)| target == id));
                let url = params["url"].as_str().or(frame["url"].as_str());
                if let Some(url) = url.filter(|_| main && frame["parentId"].is_null()) {
                    self.address = plain(url);
                }
            }
            Some("Target.targetDestroyed") => {
                let shown = self.pages.last().cloned();
                (self.pages).retain(|(target, _)| params["targetId"] != target.as_str());
                if self.pages.last() != shown.as_ref() {
                    self.given = None; // The page under it shows, and is told its size.
                    self.pending = None;
                }
            }
            Some("Inspector.targetCrashed") => {
                self.asks
                    .push_back(Ask::Message("The page crashed: F5 loads it again".into()));
            }
            Some("Runtime.bindingCalled") => {
                let list: Value =
                    serde_json::from_str(params["payload"].as_str().unwrap_or_default())
                        .unwrap_or_default();
                let labels = list["labels"].as_array().map_or(&[][..], Vec::as_slice);
                let labels: Vec<String> = (labels.iter())
                    .map(|label| plain(label.as_str().unwrap_or_default()))
                    .collect();
                if !labels.is_empty() {
                    let at = list["at"].as_u64().unwrap_or(0) as usize;
                    self.asks.push_back(Ask::Choose(labels.clone(), at));
                    self.pending = Some(Pending::Select(labels));
                }
            }
            Some("Page.fileChooserOpened") => {
                self.asks.push_back(Ask::File);
                self.pending = Some(Pending::File(params["backendNodeId"].clone()));
            }
            Some("Page.javascriptDialogOpening") => {
                let said = plain(params["message"].as_str().unwrap_or_default());
                let answer = json!({"accept": true});
                match params["type"].as_str() {
                    Some("confirm") => self.asks.push_back(Ask::Confirm(said)),
                    Some("prompt") => {
                        let value = plain(params["defaultPrompt"].as_str().unwrap_or_default());
                        self.asks.push_back(Ask::Text(said, value));
                    }
                    // Leaving a page, and an alert, which only says something.
                    kind => {
                        if kind == Some("alert") {
                            self.asks.push_back(Ask::Message(said));
                        }
                        return self.page("Page.handleJavaScriptDialog", answer);
                    }
                }
                self.pending = Some(Pending::Dialog);
            }
            _ => {}
        }
    }

    /// A page to show, over the others: the first, or a window one opened.
    fn add_page(&mut self, target: String, session: String) {
        let first = self.pages.is_empty();
        if !first {
            // The one it covers stops sending pictures.
            self.page("Page.stopScreencast", json!({}));
        }
        self.pages.push((target, session));
        self.given = None;
        self.page("Page.enable", json!({}));
        self.page("Runtime.enable", json!({}));
        self.page("Runtime.addBinding", json!({"name": "kalipso"}));
        let script = json!({"source": SCRIPT});
        self.page("Page.addScriptToEvaluateOnNewDocument", script);
        self.run(SCRIPT); // For what it loaded before.
        let files = json!({"enabled": true});
        self.page("Page.setInterceptFileChooserDialog", files);
        if first {
            self.go(self.address.clone());
        }
    }

    /// Gives the page the size of `room` pixels or its device's, and has it send pictures.
    fn give_size(&mut self, room: (u32, u32)) {
        let now = given(self.size, self.turned, room, media::cell_size().1);
        if self.given == Some(now) || self.pages.is_empty() || now.width == 0 || now.height == 0 {
            return;
        }
        self.given = Some(now);
        let metrics = json!({
            "width": now.width,
            "height": now.height,
            "deviceScaleFactor": now.scale,
            "mobile": now.touch,
        });
        self.page("Emulation.setDeviceMetricsOverride", metrics);
        let touch = json!({"enabled": now.touch});
        self.page("Emulation.setTouchEmulationEnabled", touch);
        self.page("Page.stopScreencast", json!({}));
        let cast = json!({
            "format": "jpeg",
            "quality": 85,
            "maxWidth": room.0,
            "maxHeight": room.1,
        });
        self.page("Page.startScreencast", cast);
    }

    /// The point of the page at `x`, `y` of the window, in pixels, if it's on the picture or a
    /// button is held, for a drag to go on past its edge.
    fn point(&self, at: (f64, f64)) -> Option<(f64, f64)> {
        let given = self.given?;
        let (x, y) = on_picture(at, self.at, self.picture, media::cell_size())?;
        let (width, height) = (f64::from(given.width), f64::from(given.height));
        let (x, y) = (x * width, y * height);
        let on = (0.0..width).contains(&x) && (0.0..height).contains(&y);
        let (x, y) = (x.clamp(0.0, width - 1.0), y.clamp(0.0, height - 1.0));
        (on || self.pressed).then_some((x / self.zoom, y / self.zoom))
    }

    fn reload(&self) {
        self.page("Page.reload", json!({}));
    }

    /// The page before this one, or from a window's first page, back out of the window.
    fn back(&self) {
        self.run("history.length > 1 || !window.opener ? history.back() : window.close()");
    }

    fn next_size(&mut self) {
        self.size = (self.size + 1) % SIZES.len();
    }
}

/// Where `at`, in the window's pixels, is on a picture `size` pixels big drawn fitted in the cells
/// `drawn`, each `cell` pixels: as shares of its width and height, from 0 to 1 inside it.
pub fn on_picture(
    (x, y): (f64, f64),
    drawn: Rect,
    (width, height): (u32, u32),
    (cell_width, cell_height): (u16, u16),
) -> Option<(f64, f64)> {
    if width == 0 || height == 0 {
        return None;
    }
    let (cell_width, cell_height) = (f64::from(cell_width), f64::from(cell_height));
    let (width, height) = (f64::from(width), f64::from(height));
    // Never made larger, made smaller to fit.
    let fit = (f64::from(drawn.width) * cell_width / width)
        .min(f64::from(drawn.height) * cell_height / height)
        .min(1.0);
    Some((
        (x - f64::from(drawn.x) * cell_width) / (width * fit),
        (y - f64::from(drawn.y) * cell_height) / (height * fit),
    ))
}

/// Decodes a `Page.screencastFrame` into `pictures`, over one not drawn yet.
fn keep_picture(message: &Value, pictures: &Mutex<Incoming>) {
    let params = &message["params"];
    let session = message["sessionId"].as_str().unwrap_or_default().to_owned();
    let data = params["data"].as_str().unwrap_or_default();
    let picture = (crate::agents::ide::unbase64(data))
        .and_then(|jpeg| image::load_from_memory_with_format(&jpeg, ImageFormat::Jpeg).ok());
    let mut incoming = pictures.lock().unwrap();
    (incoming.drawn).push((session.clone(), params["sessionId"].clone()));
    if let Some(picture) = picture {
        let zoom = params["metadata"]["pageScaleFactor"]
            .as_f64()
            .filter(|zoom| *zoom > 0.0);
        incoming.picture = Some((session, picture.into_rgb8(), zoom.unwrap_or(1.0)));
    }
}

/// The protocol's name of a key, its `code` and its Windows key code.
fn key_names(code: KeyCode) -> Option<(String, String, u32)> {
    let named = |name: &str, number| Some((name.to_owned(), name.to_owned(), number));
    match code {
        KeyCode::Enter => named("Enter", 13),
        KeyCode::Tab | KeyCode::BackTab => named("Tab", 9),
        KeyCode::Backspace => named("Backspace", 8),
        KeyCode::Esc => named("Escape", 27),
        KeyCode::PageUp => named("PageUp", 33),
        KeyCode::PageDown => named("PageDown", 34),
        KeyCode::End => named("End", 35),
        KeyCode::Home => named("Home", 36),
        KeyCode::Left => named("ArrowLeft", 37),
        KeyCode::Up => named("ArrowUp", 38),
        KeyCode::Right => named("ArrowRight", 39),
        KeyCode::Down => named("ArrowDown", 40),
        KeyCode::Insert => named("Insert", 45),
        KeyCode::Delete => named("Delete", 46),
        KeyCode::F(n) => named(&format!("F{n}"), 111 + u32::from(n)),
        KeyCode::Char(c) => {
            let upper = c.to_ascii_uppercase();
            let (code, number) = match upper {
                'A'..='Z' => (format!("Key{upper}"), upper as u32),
                '0'..='9' => (format!("Digit{upper}"), upper as u32),
                ' ' => ("Space".to_owned(), 32),
                _ => (String::new(), 0),
            };
            Some((c.to_string(), code, number))
        }
        _ => None,
    }
}

/// The two messages that press and release `key`.
fn key_messages(key: KeyEvent) -> Option<[Value; 2]> {
    let (name, code, number) = key_names(key.code)?;
    let has = |modifier, bit| {
        if key.modifiers.contains(modifier) {
            bit
        } else {
            0
        }
    };
    let shift = key.code == KeyCode::BackTab || key.modifiers.contains(KeyModifiers::SHIFT);
    let modifiers =
        has(KeyModifiers::ALT, 1) | has(KeyModifiers::CONTROL, 2) | if shift { 8 } else { 0 };
    let mut down = json!({
        "type": "rawKeyDown",
        "key": name,
        "code": code,
        "windowsVirtualKeyCode": number,
        "modifiers": modifiers,
    });
    // What it types, when it does.
    let text = match key.code {
        KeyCode::Char(c) if modifiers & 3 == 0 => Some(c.to_string()),
        KeyCode::Enter => Some("\r".to_owned()),
        _ => None,
    };
    if let Some(text) = text {
        down["type"] = json!("keyDown");
        down["text"] = json!(text);
    }
    // The editing keys by name, which a browser without a window doesn't take from the keyboard
    // on every system.
    if modifiers == 2 {
        let command = match key.code {
            KeyCode::Char('a') => "selectAll",
            KeyCode::Char('x') => "cut",
            KeyCode::Char('z') => "undo",
            KeyCode::Char('y') => "redo",
            _ => "",
        };
        if !command.is_empty() {
            down["commands"] = json!([command]);
        }
    }
    let mut up = down.clone();
    up["type"] = json!("keyUp");
    for field in ["text", "commands"] {
        up.as_object_mut()?.remove(field);
    }
    Some([down, up])
}

impl Live for Browser {
    fn toolbar(&self, wide: bool) -> Toolbar {
        let sizes = (SIZES.iter().enumerate())
            .filter(|(index, _)| wide || *index == self.size)
            .map(|(index, (name, ..))| {
                // Alone, it goes on to the next.
                let to = if wide {
                    index
                } else {
                    (index + 1) % SIZES.len()
                };
                Tool::new(*name, Button::Size(to), wide && index == self.size)
            });
        let mut right: Vec<Tool> = sizes.collect();
        if SIZES[self.size].1.is_some() {
            right.push(Tool::new("Turn", Button::Turn, self.turned));
        }
        right.push(Tool::new("Open", Button::Open, false));
        Toolbar {
            left: vec![
                Tool::new("‹", Button::Back, false),
                Tool::new("›", Button::Forward, false),
                Tool::new("Reload", Button::Reload, false),
            ],
            middle: Tool::new(self.address.clone(), Button::Address, false),
            right,
        }
    }

    fn press(&mut self, button: Button) {
        match button {
            Button::Back => self.back(),
            Button::Forward => self.run("history.forward()"),
            Button::Reload => self.reload(),
            Button::Address => self.asks.push_back(Ask::Address(self.address.clone())),
            Button::Size(size) => self.size = size,
            Button::Turn => self.turned = !self.turned,
            Button::Open => self.asks.push_back(Ask::Open(self.address.clone())),
            _ => {}
        }
    }

    fn draw(&mut self, frame: &mut Frame, area: Rect, _focused: bool, still: bool) {
        self.give_size(media::pixels(area));
        // Under a popup it stays as it is, or a new picture would cover the popup.
        if !still {
            let mut incoming = self.incoming.lock().unwrap();
            let (picture, drawn) = (incoming.picture.take(), std::mem::take(&mut incoming.drawn));
            drop(incoming);
            if let Some((session, picture, zoom)) = picture
                && self.session() == Some(session.as_str())
            {
                (self.picture, self.zoom) = (picture.dimensions(), zoom);
                let picture = DynamicImage::ImageRgb8(picture);
                self.shown = Some(Shown::new(picture, String::new()));
            }
            for (session, number) in drawn {
                let params = json!({"sessionId": number});
                self.tell(Some(&session), "Page.screencastFrameAck", params);
            }
        }
        match &mut self.shown {
            Some(shown) => self.at = media::draw_picture(frame, area, shown),
            None => say(frame, area, "Opening the page…"),
        }
    }

    fn key(&mut self, key: KeyEvent, clipboard: &str) {
        match (key.code, key.modifiers) {
            (KeyCode::Char('l'), KeyModifiers::CONTROL) => self.press(Button::Address),
            (KeyCode::Char('r'), KeyModifiers::CONTROL) => self.reload(),
            (KeyCode::F(5), KeyModifiers::NONE) => self.reload(),
            (KeyCode::F(6), KeyModifiers::NONE) => self.next_size(),
            (KeyCode::Char('v'), KeyModifiers::CONTROL) => self.paste(clipboard),
            (code, modifiers) => {
                if modifiers == KeyModifiers::CONTROL
                    && matches!(code, KeyCode::Char('c' | 'x'))
                    && let Some(session) = self.session()
                {
                    // What's selected in a field isn't in the page's selection.
                    let script = "(field => field && field.selectionStart != null
                        ? field.value.slice(field.selectionStart, field.selectionEnd)
                        : getSelection().toString())(document.activeElement)";
                    let params = json!({"expression": script});
                    let id = self.tell(Some(session), "Runtime.evaluate", params);
                    self.copying.set(id);
                }
                for message in key_messages(key).into_iter().flatten() {
                    self.page("Input.dispatchKeyEvent", message);
                }
            }
        }
    }

    fn mouse(&mut self, mouse: MouseEvent, at: (f64, f64)) {
        let Some((x, y)) = self.point(at) else {
            return;
        };
        let touch = self.given.is_some_and(|given| given.touch);
        let (kind, button) = match mouse.kind {
            MouseEventKind::Down(button) => ("mousePressed", Some(button)),
            MouseEventKind::Up(button) => ("mouseReleased", Some(button)),
            MouseEventKind::Drag(button) => ("mouseMoved", Some(button)),
            MouseEventKind::Moved => ("mouseMoved", None),
            MouseEventKind::ScrollUp => ("mouseWheel", None),
            MouseEventKind::ScrollDown => ("mouseWheel", None),
            _ => return,
        };
        match mouse.kind {
            MouseEventKind::Down(_) => self.pressed = true,
            MouseEventKind::Up(_) if !self.pressed => return, // It went down elsewhere.
            MouseEventKind::Drag(_) if !self.pressed => return,
            MouseEventKind::Up(_) => self.pressed = false,
            _ => {}
        }
        if touch && button == Some(MouseButton::Left) {
            let (kind, points) = match mouse.kind {
                MouseEventKind::Down(_) => ("touchStart", json!([{"x": x, "y": y}])),
                MouseEventKind::Drag(_) => ("touchMove", json!([{"x": x, "y": y}])),
                _ => ("touchEnd", json!([])),
            };
            let params = json!({"type": kind, "touchPoints": points});
            return self.page("Input.dispatchTouchEvent", params);
        }
        let has = |modifier, bit| {
            if mouse.modifiers.contains(modifier) {
                bit
            } else {
                0
            }
        };
        let mut params = json!({
            "type": kind,
            "x": x,
            "y": y,
            "button": match button {
                Some(MouseButton::Left) => "left",
                Some(MouseButton::Right) => "right",
                Some(MouseButton::Middle) => "middle",
                None => "none",
            },
            "modifiers": has(KeyModifiers::ALT, 1) | has(KeyModifiers::CONTROL, 2)
                | has(KeyModifiers::SHIFT, 8),
        });
        match mouse.kind {
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let up = mouse.kind == MouseEventKind::ScrollUp;
                params["deltaX"] = json!(0);
                params["deltaY"] = json!(if up { -100 } else { 100 });
            }
            MouseEventKind::Down(_) | MouseEventKind::Up(_) => params["clickCount"] = json!(1),
            _ => {}
        }
        self.page("Input.dispatchMouseEvent", params);
    }

    fn paste(&mut self, text: &str) {
        self.page("Input.insertText", json!({"text": text}));
    }

    fn hide(&mut self) {
        if self.given.take().is_some() {
            self.page("Page.stopScreencast", json!({}));
        }
    }

    fn next_ask(&mut self) -> Option<Ask> {
        self.asks.pop_front()
    }

    fn on_message(&mut self, id: u64, message: &Value) {
        self.on_browser(id, message);
    }

    fn shows_picture(&self) -> bool {
        self.shown.is_some()
    }

    fn answer(&mut self, answer: Option<&str>) {
        match self.pending.take() {
            Some(Pending::Dialog) => {
                let mut params = json!({"accept": answer.is_some()});
                if let Some(text) = answer.filter(|text| !text.is_empty()) {
                    params["promptText"] = json!(text);
                }
                self.page("Page.handleJavaScriptDialog", params);
            }
            Some(Pending::Select(labels)) => {
                let Some(index) = labels
                    .iter()
                    .position(|label| Some(label.as_str()) == answer)
                else {
                    return;
                };
                self.run(&format!(
                    "(select => {{
                        select.selectedIndex = {index};
                        for (const type of ['input', 'change'])
                            select.dispatchEvent(new Event(type, {{ bubbles: true }}));
                    }})(window.__kalipsoSelect)"
                ));
            }
            Some(Pending::File(node)) => {
                if let Some(path) = answer {
                    let files = json!([self.root.join(path)]);
                    let params = json!({"files": files, "backendNodeId": node});
                    self.page("DOM.setFileInputFiles", params);
                }
            }
            None => {}
        }
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        // Asked to, it saves its cookies first. Its pipe closing ends it too, as when Kalipso is
        // killed.
        self.tell(None, "Browser.close", json!({}));
        self.out = None;
        if let Some(mut child) = self.child.take() {
            thread::spawn(move || {
                for _ in 0..30 {
                    if !matches!(child.try_wait(), Ok(None)) {
                        return;
                    }
                    thread::sleep(Duration::from_millis(100));
                }
                let _ = child.kill();
                let _ = child.wait();
            });
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/browser.rs"]
mod tests;
