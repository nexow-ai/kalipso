//! The App view: the app being made, live, in place of the Editor or the Terminal pane, for those
//! who'd rather see it than its code. Its tabs show a web page, a phone and a program. Each draws
//! pictures, as the video viewer does, and passes the mouse and the keys on.

use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::SyncSender;
use std::time::Duration;

use crossterm::event::{KeyEvent, MouseButton, MouseEvent, MouseEventKind};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use regex::Regex;
use serde_json::{Value, json};
use unicode_width::UnicodeWidthStr;

use crate::app::{Event, Focus};
use crate::panes::browser::{self, Browser};
use crate::panes::media;
use crate::panes::phone::{self, Devices, Phone};
use crate::panes::screen::{self, Screen};
use crate::project::lsp::find_program;
use crate::project::tasks;
use crate::ui::start::{Act, Row, Start};
use crate::ui::theme;
use crate::ui::widgets::{TabHits, tab_line};

pub const TABS: [&str; 3] = ["Browser", "Mobile", "Desktop"];
pub const BROWSER: usize = 0;
pub const MOBILE: usize = 1;
pub const DESKTOP: usize = 2;
/// Where the docs tell of it.
pub const DOCS: &str = "https://kalipso.sh/docs/editor/#the-app-view";
/// The footer's keys for each tab while it runs something. The pane's usual keys still work.
const HINTS: [&str; 3] = [
    "Ctrl+L address  F5 reload  F6 size  Alt+W close",
    "Esc back  Alt+W close",
    "Alt+W stop",
];
/// The most tasks the Desktop tab lists.
const TASK_ROWS: usize = 8;

/// One of the tabs' running things: a browser, a phone or a program.
pub trait Live {
    /// Its buttons over the picture. `wide` is whether all of them fit.
    fn toolbar(&self, wide: bool) -> Toolbar;
    fn press(&mut self, button: Button);
    /// Draws it into `area`. While `still`, the picture drawn last stays, so a newer one doesn't
    /// cover a popup.
    fn draw(&mut self, frame: &mut Frame, area: Rect, focused: bool, still: bool);
    fn key(&mut self, key: KeyEvent, clipboard: &str);
    /// The mouse at `at`, in the window's pixels.
    fn mouse(&mut self, mouse: MouseEvent, at: (f64, f64));
    fn paste(&mut self, text: &str);
    /// It isn't shown: it stops taking pictures until drawn again.
    fn hide(&mut self);
    /// What it needs from the user or Kalipso, one at a time.
    fn next_ask(&mut self) -> Option<Ask>;
    /// The user's answer to the last question it asked, `None` when put away.
    fn answer(&mut self, answer: Option<&str>);
    /// What its threads say, as `Event::Live`. Each has its own `id`.
    fn on_message(&mut self, id: u64, message: &Value);
    /// Whether it draws a picture now, which a popup over it must have drawn again once closed.
    fn shows_picture(&self) -> bool;
}

/// What a running thing needs.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// An address to go to, starting from this one.
    Address(String),
    /// One of these, the one at the index picked first.
    Choose(Vec<String>, usize),
    /// Yes or no to this.
    Confirm(String),
    /// Some text: what to type it for, and what it starts as.
    Text(String, String),
    /// A file of the project.
    File,
    /// A command to run, starting from this one.
    Command(String),
    Message(String),
    Copy(String),
    /// To open this in the system's browser.
    Open(String),
    /// It ended, and why.
    Ended(String),
}

/// The toolbar's buttons.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    Back,
    Forward,
    Reload,
    Address,
    Size(usize),
    Turn,
    Open,
    Home,
    Recents,
    Again,
    Window,
    Output,
}

pub struct Tool {
    pub label: String,
    pub button: Button,
    /// Lit, as the size in use is.
    pub on: bool,
}

impl Tool {
    pub fn new(label: impl Into<String>, button: Button, on: bool) -> Tool {
        Tool {
            label: label.into(),
            button,
            on,
        }
    }
}

/// Buttons at the left, one that takes the room left in the middle, and buttons at the right.
pub struct Toolbar {
    pub left: Vec<Tool>,
    pub middle: Tool,
    pub right: Vec<Tool>,
}

/// What starting a tab's start page's row does.
#[derive(Clone, Debug, PartialEq)]
pub enum Go {
    Browse(String),
    Address,
    /// Runs this task in a Terminal tab, and opens the address it prints.
    DevServer(String),
    /// A running phone, by its serial, an emulator to start, by its name, and an iPhone simulator,
    /// by its id.
    Device(String),
    Emulator(String),
    Simulator(String),
    /// Looks for phones again.
    Look,
    Run(String),
    RunTyped,
}

/// The switcher's buttons, on the top border of the pane the App view takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Switch {
    Code,
    App,
    Move,
}

pub struct AppView {
    pub shown: bool,
    /// The pane it takes the place of: the Editor's or the Terminal pane's.
    pub side: Focus,
    pub tab: usize,
    pub browser: Option<Browser>,
    pub phone: Option<Phone>,
    pub screen: Option<Screen>,
    starts: [Start; 3],
    tabs: TabHits,
    tools: Vec<(Button, Rect)>,
    switch: Vec<(Switch, Rect)>,
    /// What was open last, for the start pages to offer again.
    pub address: String,
    pub command: String,
    /// The page size, an index into `browser::SIZES`, and whether it's on its side.
    pub size: usize,
    pub turned: bool,
    /// The dev servers the Terminal tabs started, by their addresses.
    pub servers: Vec<String>,
    /// Whether the first server found from now on opens, as a dev server was started.
    pub awaiting: bool,
    /// The project's tasks, read again now and then.
    pub tasks: Vec<String>,
    pub devices: Option<Devices>,
    /// The tab whose question is open, until it's answered.
    pub asking: Option<usize>,
    root: PathBuf,
    tx: SyncSender<Event>,
}

/// An id for a running thing's messages.
pub fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// `program`, started in a systemd scope of its own where there is one: Linux kills a whole scope
/// when memory runs out, which would otherwise be the window Kalipso runs in.
pub fn apart(program: &Path) -> Command {
    let bus = std::env::var_os("XDG_RUNTIME_DIR").map(|dir| Path::new(&dir).join("bus"));
    // ponytail: trusts the user's systemd when its bus is there; check `systemd-run` works first
    // if some system has the bus without a user manager.
    if !(cfg!(target_os = "linux") && bus.is_some_and(|bus| bus.exists()))
        || find_program("systemd-run").is_none()
    {
        return Command::new(program);
    }
    let mut command = Command::new("systemd-run");
    (command.args(["--user", "--scope", "--quiet", "--collect", "--"])).arg(program);
    command
}

/// Text from a page or a program, safe to draw: no control characters.
pub fn plain(text: &str) -> String {
    let text: String = (text.chars())
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    text.trim().to_owned()
}

/// A gray line of text in the middle of `area`.
pub fn say(frame: &mut Frame, area: Rect, text: &str) {
    let y = area.y + area.height / 3;
    let rest = Rect {
        y,
        height: area.bottom() - y,
        ..area
    };
    let words = Paragraph::new(text.to_owned())
        .style(Style::new().fg(theme::MUTED))
        .centered()
        .wrap(Wrap { trim: true });
    frame.render_widget(words, rest);
}

/// The http addresses on this computer in `text`, as dev servers print them.
pub fn servers_in(text: &str) -> Vec<String> {
    static FIND: OnceLock<Regex> = OnceLock::new();
    let find = FIND.get_or_init(|| {
        Regex::new(r#"https?://(localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1?\]):\d{2,5}[^\s'"<>`]*"#)
            .unwrap()
    });
    let mut found: Vec<String> = Vec::new();
    for hit in find.captures_iter(text) {
        let address = hit[0].trim_end_matches(['.', ',', ';', ')', ']', ':']);
        // Those that listen everywhere are reached here.
        let address = match &hit[1] {
            "0.0.0.0" | "[::]" => address.replacen(&hit[1], "localhost", 1),
            _ => address.to_owned(),
        };
        let address = address.strip_suffix('/').unwrap_or(&address).to_owned();
        if !found.contains(&address) {
            found.push(address);
        }
    }
    found
}

/// Whether a server listens on `address`'s port here.
fn listening(address: &str) -> bool {
    let port = (address.rsplit_once(':'))
        .and_then(|(_, rest)| rest.split('/').next()?.parse::<u16>().ok());
    let Some(port) = port else {
        return false;
    };
    let wait = Duration::from_millis(50);
    ["127.0.0.1", "[::1]"].iter().any(|host| {
        let at: SocketAddr = format!("{host}:{port}").parse().unwrap();
        TcpStream::connect_timeout(&at, wait).is_ok()
    })
}

/// The task likeliest to start a dev server, if the project has one.
pub fn dev_task(tasks: &[String]) -> Option<&String> {
    ["dev", "start", "serve", "preview"]
        .iter()
        .find_map(|name| {
            let ends = |task: &&String| task.ends_with(&format!(" run {name}"));
            tasks.iter().find(ends)
        })
}

/// `text` cut to `width` columns, with a … when cut.
fn cut(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_owned();
    }
    let mut out = String::new();
    for c in text.chars() {
        if out.width() + c.to_string().width() + 1 > width {
            break;
        }
        out.push(c);
    }
    out + "…"
}

/// Draws `bar` on the row `area`. Returns where each button went.
fn draw_toolbar(frame: &mut Frame, area: Rect, bar: Toolbar) -> Vec<(Button, Rect)> {
    let width = |tool: &Tool| tool.label.width() as u16 + 2;
    let sides: u16 = (bar.left.iter().chain(&bar.right)).map(width).sum();
    let middle = area.width.saturating_sub(sides + 2);
    let (mut spans, mut hits, mut x) = (Vec::new(), Vec::new(), area.x);
    let field = Style::new().fg(Color::White).bg(Color::DarkGray);
    let tools = (bar.left.iter().map(|tool| (tool, false)))
        .chain([(&bar.middle, true)])
        .chain(bar.right.iter().map(|tool| (tool, false)));
    for (tool, is_middle) in tools {
        let (label, style, gap) = match is_middle {
            true => {
                let label = cut(&tool.label, middle.saturating_sub(2) as usize);
                let label = format!(" {label:<w$} ", w = middle.saturating_sub(2) as usize);
                (label, field, " ")
            }
            false if tool.on => (
                format!(" {} ", tool.label),
                Style::new().fg(Color::Black).bg(Color::Gray),
                "",
            ),
            false => (
                format!(" {} ", tool.label),
                Style::new().fg(Color::Gray),
                "",
            ),
        };
        let wide = label.width() as u16;
        if is_middle && middle < 6 || x + wide > area.right() {
            continue;
        }
        spans.push(Span::raw(gap));
        x += gap.len() as u16;
        hits.push((tool.button, Rect::new(x, area.y, wide, 1)));
        spans.push(Span::styled(label, style));
        spans.push(Span::raw(gap));
        x += wide + gap.len() as u16;
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
    hits
}

impl AppView {
    pub fn new(root: PathBuf, tx: SyncSender<Event>) -> AppView {
        AppView {
            shown: false,
            side: Focus::Editor,
            tab: BROWSER,
            browser: None,
            phone: None,
            screen: None,
            starts: Default::default(),
            tabs: TabHits::default(),
            tools: Vec::new(),
            switch: Vec::new(),
            address: String::new(),
            command: String::new(),
            size: 0,
            turned: false,
            servers: Vec::new(),
            awaiting: false,
            tasks: Vec::new(),
            devices: None,
            asking: None,
            root,
            tx,
        }
    }

    /// Whether it shows in `pane`.
    pub fn covers(&self, pane: Focus) -> bool {
        self.shown && self.side == pane
    }

    fn live_at(&mut self, tab: usize) -> Option<&mut dyn Live> {
        match tab {
            BROWSER => self.browser.as_mut().map(|it| it as &mut dyn Live),
            MOBILE => self.phone.as_mut().map(|it| it as &mut dyn Live),
            _ => self.screen.as_mut().map(|it| it as &mut dyn Live),
        }
    }

    pub fn running(&self, tab: usize) -> bool {
        match tab {
            BROWSER => self.browser.is_some(),
            MOBILE => self.phone.is_some(),
            _ => self.screen.is_some(),
        }
    }

    pub fn show(&mut self) {
        self.shown = true;
        self.refresh();
    }

    /// Goes back to the code: what runs keeps running, without taking pictures.
    pub fn hide(&mut self) {
        self.shown = false;
        for tab in 0..TABS.len() {
            if let Some(live) = self.live_at(tab) {
                live.hide();
            }
        }
    }

    pub fn set_tab(&mut self, tab: usize) {
        if tab >= TABS.len() || tab == self.tab {
            return;
        }
        if let Some(live) = self.live_at(self.tab) {
            live.hide();
        }
        self.tab = tab;
        self.refresh();
    }

    /// Reads what the start page shown lists, as it may have changed.
    pub fn refresh(&mut self) {
        match self.tab {
            MOBILE if self.phone.is_none() => phone::list(self.tx.clone()),
            BROWSER | DESKTOP => self.tasks = tasks::find(&self.root),
            _ => {}
        }
    }

    /// Ends what tab `tab` runs, keeping what it showed for its start page to offer again.
    pub fn close(&mut self, tab: usize) {
        match tab {
            BROWSER => {
                if let Some(browser) = self.browser.take() {
                    (self.address, self.size, self.turned) =
                        (browser.address.clone(), browser.size, browser.turned);
                }
            }
            MOBILE => self.phone = None,
            _ => {
                if let Some(screen) = self.screen.take() {
                    self.command = screen.command.clone();
                }
            }
        }
        if self.asking == Some(tab) {
            self.asking = None;
        }
        self.refresh();
    }

    /// The footer's keys for what the tab shown runs.
    pub fn hints(&self) -> Option<&'static str> {
        self.running(self.tab).then(|| HINTS[self.tab])
    }

    pub fn shows_picture(&self) -> bool {
        let live: Option<&dyn Live> = match self.tab {
            BROWSER => self.browser.as_ref().map(|it| it as &dyn Live),
            MOBILE => self.phone.as_ref().map(|it| it as &dyn Live),
            _ => self.screen.as_ref().map(|it| it as &dyn Live),
        };
        self.shown && live.is_some_and(Live::shows_picture)
    }

    /// Draws its tabs and the one shown into `area`: what it runs, or else its start page, with
    /// `rows`.
    pub fn draw(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        focused: bool,
        still: bool,
        rows: Vec<Row>,
    ) {
        if area.height < 3 || area.width == 0 {
            return;
        }
        let [top, rest] = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(area);
        let titles = TABS.map(str::to_owned);
        let marks: Vec<Span<'static>> = (0..TABS.len())
            .map(|tab| match self.running(tab) {
                true => Span::styled("●", Style::new().fg(Color::Green)),
                false => Span::raw(""),
            })
            .collect();
        let (line, hits) = tab_line(&titles, &marks, self.tab, top);
        frame.render_widget(Paragraph::new(line), top);
        self.tabs = hits;
        let wide = rest.width >= 70;
        let tab = self.tab;
        self.tools = match self.live_at(tab) {
            Some(live) => {
                let [bar, body] =
                    Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(rest);
                let tools = draw_toolbar(frame, bar, live.toolbar(wide));
                live.draw(frame, body, focused, still);
                tools
            }
            None => {
                self.starts[tab].draw(frame, rest, rows, focused);
                Vec::new()
            }
        };
    }

    /// How wide the switcher is on pane `pane`: only on the one it takes.
    pub fn switch_width(&self, pane: Focus) -> u16 {
        if pane != self.side {
            return 0;
        }
        let code = if pane == Focus::Editor { 8 } else { 10 };
        code + 5 + 3
    }

    /// Draws the switcher at the right end of the top border of `area`, pane `pane`'s, when
    /// there's room for it beside `title`: Editor or Terminal, App, and the arrow that moves it.
    /// The arrow stays while the App is hidden, so the other two don't shift under the mouse.
    pub fn draw_switch(&mut self, frame: &mut Frame, area: Rect, pane: Focus, title: u16) {
        self.switch.clear();
        let width = self.switch_width(pane);
        if width == 0 || area.width < title + width + 3 {
            return;
        }
        let code = if pane == Focus::Editor {
            "Editor"
        } else {
            "Terminal"
        };
        let arrow = if pane == Focus::Editor { "→" } else { "←" };
        let lit = Style::new().fg(Color::Black).bg(Color::Gray);
        let dim = Style::new().fg(Color::Gray);
        let accent = Style::new()
            .fg(theme::accent())
            .add_modifier(Modifier::BOLD);
        let items = [
            (Switch::Code, code, if self.shown { dim } else { lit }),
            (Switch::App, "App", if self.shown { lit } else { dim }),
            (Switch::Move, arrow, accent),
        ];
        let mut x = area.right() - 2 - width;
        let mut spans = Vec::new();
        for (switch, label, style) in items {
            let label = format!(" {label} ");
            let wide = label.width() as u16;
            self.switch.push((switch, Rect::new(x, area.y, wide, 1)));
            spans.push(Span::styled(label, style));
            x += wide;
        }
        let at = Rect::new(area.right() - 2 - width, area.y, width, 1);
        frame.render_widget(Paragraph::new(Line::from(spans)), at);
    }

    pub fn switch_at(&self, column: u16, row: u16) -> Option<Switch> {
        let at = Position::new(column, row);
        (self.switch.iter()).find_map(|&(switch, rect)| rect.contains(at).then_some(switch))
    }

    /// Keys for what the tab shown runs, or for its start page. Returns what a row does.
    pub fn key(&mut self, key: KeyEvent, clipboard: &str) -> Option<Act> {
        let tab = self.tab;
        match self.live_at(tab) {
            Some(live) => {
                live.key(key, clipboard);
                None
            }
            None => self.starts[tab].key(key),
        }
    }

    /// The mouse over it, at `pixels` in the window when the terminal tells them. Returns what a
    /// start page's row does.
    pub fn mouse(&mut self, mouse: MouseEvent, pixels: Option<(u32, u32)>) -> Option<Act> {
        let (column, row) = (mouse.column, mouse.row);
        let at = Position::new(column, row);
        if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
            if let Some(tab) = self.tabs.at(column, row) {
                self.set_tab(tab);
                return None;
            }
            if let Some(&(button, _)) = self.tools.iter().find(|(_, rect)| rect.contains(at)) {
                let tab = self.tab;
                if let Some(live) = self.live_at(tab) {
                    live.press(button);
                }
                return None;
            }
        }
        let tab = self.tab;
        if let Some(live) = self.live_at(tab) {
            // The middle of the cell, when the terminal doesn't tell the pixel.
            let (width, height) = media::cell_size();
            let at = pixels.map_or(
                (
                    (f64::from(column) + 0.5) * f64::from(width),
                    (f64::from(row) + 0.5) * f64::from(height),
                ),
                |(x, y)| (f64::from(x), f64::from(y)),
            );
            live.mouse(mouse, at);
            return None;
        }
        if mouse.kind == MouseEventKind::Moved {
            self.starts[tab].hover(column, row);
            return None;
        }
        self.starts[tab].mouse(mouse.kind, column, row)
    }

    /// Lights up the start page's row under the mouse. Returns whether that changed anything.
    pub fn hover(&mut self, column: u16, row: u16) -> bool {
        let tab = self.tab;
        !self.running(tab) && self.starts[tab].hover(column, row)
    }

    pub fn paste(&mut self, text: &str) {
        let tab = self.tab;
        if let Some(live) = self.live_at(tab) {
            live.paste(text);
        }
    }

    pub fn on_message(&mut self, id: u64, message: &Value) {
        for tab in 0..TABS.len() {
            if let Some(live) = self.live_at(tab) {
                live.on_message(id, message);
            }
        }
    }

    /// The next thing a tab needs, the one shown first, with which tab asks.
    pub fn next_ask(&mut self) -> Option<(usize, Ask)> {
        let order = [self.tab, BROWSER, MOBILE, DESKTOP];
        order
            .into_iter()
            .find_map(|tab| Some((tab, self.live_at(tab)?.next_ask()?)))
    }

    pub fn answer(&mut self, tab: usize, answer: Option<&str>) {
        if let Some(live) = self.live_at(tab) {
            live.answer(answer);
        }
    }

    /// Keeps the dev servers that `text`, the Terminal tabs', names and that still listen.
    /// Returns one that showed up while `awaiting` one, to open.
    pub fn update_servers(&mut self, text: &str) -> Option<String> {
        let mut found = self.servers.clone();
        for address in servers_in(text) {
            if !found.contains(&address) {
                found.push(address);
            }
        }
        found.retain(|address| listening(address));
        let new = (found.iter()).find(|address| !self.servers.contains(address));
        let open = new.filter(|_| self.awaiting).cloned();
        self.awaiting &= open.is_none();
        self.servers = found;
        open
    }

    /// Its start page's rows, for tab `tab`.
    pub fn rows(&self, tab: usize) -> Vec<Row> {
        let go = |label: String, note: &str, go: Go| Row::new(label, note, Act::App(go));
        let mut rows = Vec::new();
        match tab {
            BROWSER => {
                rows.push(Row::heading("Open"));
                for server in &self.servers {
                    rows.push(go(server.clone(), "running", Go::Browse(server.clone())));
                }
                if self.servers.is_empty()
                    && let Some(task) = dev_task(&self.tasks)
                {
                    let label = format!("Start the dev server: {task}");
                    rows.push(go(label, "", Go::DevServer(task.clone())));
                }
                if !self.address.is_empty() && !self.servers.contains(&self.address) {
                    let label = format!("Open {} again", self.address);
                    rows.push(go(label, "", Go::Browse(self.address.clone())));
                }
                for name in ["index.html", "public/index.html", "dist/index.html"] {
                    let path = self.root.join(name);
                    if path.is_file() {
                        let address = browser::file_address(&path);
                        rows.push(go(name.to_owned(), "file", Go::Browse(address)));
                    }
                }
                rows.push(go("Go to an address…".into(), "Ctrl+L", Go::Address));
            }
            MOBILE => {
                rows.push(Row::heading("Android"));
                match &self.devices {
                    None => rows.push(go("Looking for phones…".into(), "", Go::Look)),
                    Some(devices) => {
                        for (serial, name) in &devices.running {
                            rows.push(go(name.clone(), serial, Go::Device(serial.clone())));
                        }
                        for avd in &devices.emulators {
                            let label = format!("Start {avd}");
                            rows.push(go(label, "emulator", Go::Emulator(avd.clone())));
                        }
                        if devices.sdk.is_none() {
                            let label = "No Android SDK: install Android Studio".to_owned();
                            rows.push(Row::new(label, "", Act::Link(phone::ANDROID_STUDIO)));
                        } else if devices.running.is_empty() && devices.emulators.is_empty() {
                            let label = "No phone: plug one in, or make an emulator".to_owned();
                            rows.push(go(label, "", Go::Look));
                        }
                        if !devices.simulators.is_empty() {
                            rows.push(Row::heading("iOS (experimental)"));
                        }
                        for (id, name) in &devices.simulators {
                            rows.push(go(name.clone(), "simulator", Go::Simulator(id.clone())));
                        }
                    }
                }
                rows.push(go("Look again".into(), "", Go::Look));
            }
            _ => {
                rows.push(Row::heading("Run"));
                if !self.command.is_empty() {
                    let label = format!("Run again: {}", self.command);
                    rows.push(go(label, "", Go::Run(self.command.clone())));
                }
                for task in self.tasks.iter().take(TASK_ROWS) {
                    rows.push(go(task.clone(), "task", Go::Run(task.clone())));
                }
                rows.push(go("Run a command…".into(), "", Go::RunTyped));
                if cfg!(target_os = "linux") && !screen::can_show_windows() {
                    rows.push(Row::new(screen::WINDOWS_NEED, "Docs", Act::Link(DOCS)));
                }
            }
        }
        rows.push(Row::heading("Learn"));
        rows.push(Row::new("The App view", "Docs", Act::Link(DOCS)));
        rows.push(Row::command(
            "Every command and its keys",
            "Show every command",
        ));
        rows
    }

    /// What to save of it with the session.
    pub fn saved(&self) -> Value {
        let (address, size, turned) = match &self.browser {
            Some(browser) => (&browser.address, browser.size, browser.turned),
            None => (&self.address, self.size, self.turned),
        };
        let command = self.screen.as_ref().map_or(&self.command, |it| &it.command);
        json!({
            "shown": self.shown,
            "right": self.side == Focus::Claude,
            "tab": self.tab,
            "address": address,
            "size": size,
            "turned": turned,
            "command": command,
        })
    }

    /// Puts back what `saved` says, but starts nothing: its start pages offer it again.
    pub fn restore(&mut self, saved: &Value) {
        let text = |key: &str| saved[key].as_str().unwrap_or_default().to_owned();
        self.side = if saved["right"] == true {
            Focus::Claude
        } else {
            Focus::Editor
        };
        self.tab = (saved["tab"].as_u64().unwrap_or(0) as usize).min(TABS.len() - 1);
        self.address = text("address");
        self.command = text("command");
        self.size = (saved["size"].as_u64().unwrap_or(0) as usize).min(browser::SIZES.len() - 1);
        self.turned = saved["turned"] == true;
        if saved["shown"] == true {
            self.show();
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/view.rs"]
mod tests;
