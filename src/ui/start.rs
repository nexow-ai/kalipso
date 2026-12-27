//! A pane's start page: with nothing open in it, a list of what to do there, with the keys that
//! do the same, and where to learn more. The Editor, the Terminal pane and the App view have one.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEventKind};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use crate::panes::term::button_style;
use crate::ui::commands;
use crate::ui::modal::keycap_spans;
use crate::ui::theme;
use crate::ui::welcome::LINKS;
use crate::ui::widgets::TabHits;

/// How wide the list gets, in columns.
const WIDTH: u16 = 60;

/// What a row does.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Runs the command of this name.
    Command(&'static str),
    /// Opens this file in the Editor.
    Open(PathBuf),
    /// Opens this page in the system's browser.
    Link(&'static str),
    /// Asks which of the project's tasks to run in a terminal.
    Task,
    /// Something of the App view's.
    App(crate::panes::view::Go),
}

/// A line of the list: what it does, or with no act, a heading.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub label: String,
    /// The keys that do the same, drawn as a keycap, or else a word on what it is.
    keys: &'static str,
    note: String,
    pub act: Option<Act>,
}

impl Row {
    pub fn heading(label: &str) -> Row {
        Row {
            label: label.to_owned(),
            keys: "",
            note: String::new(),
            act: None,
        }
    }

    pub fn new(label: impl Into<String>, note: impl Into<String>, act: Act) -> Row {
        Row {
            label: label.into(),
            keys: "",
            note: note.into(),
            act: Some(act),
        }
    }

    /// The command `name`, called `label` here, with its keys.
    pub fn command(label: &str, name: &'static str) -> Row {
        let keys = commands::named(name).map_or("", |command| command.keys);
        Row {
            keys,
            ..Row::new(label, "", Act::Command(name))
        }
    }

    /// The page of kalipso.sh that the welcome lists as `title`.
    pub fn link(title: &str) -> Option<Row> {
        let (kind, title, url) = LINKS.iter().find(|(_, name, _)| *name == title)?;
        Some(Row::new(*title, *kind, Act::Link(url)))
    }

    fn line(&self, width: usize) -> Line<'static> {
        let label = format!("  {}", self.label);
        let used = label.width();
        let mut line = Line::from(label);
        if !self.keys.is_empty() {
            line.extend(keycap_spans(self.keys, used, width));
        } else if !self.note.is_empty() && used + self.note.width() + 3 <= width {
            let gap = width - used - self.note.width() - 2;
            line.push_span(Span::raw(" ".repeat(gap)));
            let note = Style::new().fg(theme::MUTED);
            line.push_span(Span::styled(format!("{}  ", self.note), note));
        }
        line
    }
}

/// A start page as it was drawn last.
#[derive(Default)]
pub struct Start {
    rows: Vec<Row>,
    selected: usize,
    hits: TabHits,
    /// Whether the mouse is on a row, which lights it up in a pane without the focus too.
    hovered: bool,
}

impl Start {
    /// Draws `rows` in the middle of `area`, with the picked one lit while it has the focus. It
    /// stays picked as others come and go around it.
    pub fn draw(&mut self, frame: &mut Frame, area: Rect, rows: Vec<Row>, focused: bool) {
        let act = |rows: &[Row], at: usize| rows.get(at).and_then(|row| row.act.clone());
        let picked = act(&self.rows, self.selected);
        if act(&rows, self.selected) != picked || picked.is_none() {
            let same = rows.iter().position(|row| row.act == picked);
            let first = || rows.iter().position(|row| row.act.is_some());
            self.selected = same
                .filter(|_| picked.is_some())
                .or_else(first)
                .unwrap_or(0);
        }
        self.rows = rows;
        self.hits = TabHits::default();
        if area.is_empty() {
            return;
        }
        // A gap comes before every heading but the first.
        let mut lines: Vec<Option<usize>> = Vec::new();
        for (index, row) in self.rows.iter().enumerate() {
            if row.act.is_none() && index > 0 {
                lines.push(None);
            }
            lines.push(Some(index));
        }
        let height = area.height as usize;
        let at = (lines.iter())
            .position(|line| *line == Some(self.selected))
            .unwrap_or(0);
        // Too long to fit, it scrolls to the picked row.
        let from = match lines.len() <= height {
            true => 0,
            false => (at + 2).saturating_sub(height).min(lines.len() - height),
        };
        let width = WIDTH.min(area.width);
        let x = area.x + (area.width - width) / 2;
        let y = area.y + (height.saturating_sub(lines.len()) / 3) as u16;
        for (row, index) in lines.iter().skip(from).take(height).enumerate() {
            let Some(index) = *index else { continue };
            let rect = Rect::new(x, y + row as u16, width, 1);
            let item = &self.rows[index];
            let mut line = match item.act {
                None => Line::styled(
                    item.label.clone(),
                    (Style::new().fg(theme::accent())).add_modifier(Modifier::BOLD),
                ),
                Some(_) => item.line(width as usize),
            };
            let mut style = Style::new();
            if index == self.selected && (focused || self.hovered) && item.act.is_some() {
                style = button_style();
                // The keycap keeps its own colors.
                for span in line.iter_mut().filter(|span| span.style.bg.is_none()) {
                    span.style = style;
                }
            }
            frame.render_widget(Paragraph::new(line).style(style), rect);
            if item.act.is_some() {
                self.hits.0.push((index, rect));
            }
        }
    }

    /// Moves `by` rows, past the headings, no further than the first or the last.
    fn step(&mut self, by: isize) {
        let rows: Vec<usize> = (0..self.rows.len())
            .filter(|&index| self.rows[index].act.is_some())
            .collect();
        let Some(last) = rows.len().checked_sub(1) else {
            return;
        };
        let at = (rows.iter().position(|&index| index == self.selected)).unwrap_or(0);
        self.selected = rows[at.saturating_add_signed(by).min(last)];
    }

    /// Moves with the arrows. Returns what the picked row does, on Enter.
    pub fn key(&mut self, key: KeyEvent) -> Option<Act> {
        match key.code {
            KeyCode::Up => self.step(-1),
            KeyCode::Down => self.step(1),
            KeyCode::PageUp => self.step(-5),
            KeyCode::PageDown => self.step(5),
            KeyCode::Home => self.step(isize::MIN),
            KeyCode::End => self.step(isize::MAX),
            KeyCode::Enter => return self.rows.get(self.selected)?.act.clone(),
            _ => {}
        }
        None
    }

    /// Lights up the row under the mouse. Returns whether that changed anything.
    pub fn hover(&mut self, column: u16, row: u16) -> bool {
        let before = (self.selected, self.hovered);
        let at = self.hits.at(column, row);
        self.hovered = at.is_some();
        self.selected = at.unwrap_or(self.selected);
        before != (self.selected, self.hovered)
    }

    /// Returns what a clicked row does. The wheel moves as the arrows do.
    pub fn mouse(&mut self, kind: MouseEventKind, column: u16, row: u16) -> Option<Act> {
        match kind {
            MouseEventKind::ScrollUp => self.step(-1),
            MouseEventKind::ScrollDown => self.step(1),
            MouseEventKind::Down(MouseButton::Left) => {
                self.selected = self.hits.at(column, row)?;
                return self.rows.get(self.selected)?.act.clone();
            }
            _ => {}
        }
        None
    }

    #[cfg(test)]
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// Where row `index` was drawn.
    #[cfg(test)]
    pub fn at(&self, index: usize) -> Rect {
        self.hits.rect(index).unwrap()
    }
}

#[cfg(test)]
#[path = "../../tests/unit/start.rs"]
mod tests;
