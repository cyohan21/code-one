//! Rune's terminal panel consumes parsed PTY snapshots. Raw escape sequences
//! never become links, clipboard requests, or other application commands.
use crate::Workspace;
use rune::{Cx, El, Key, KeyEvent, TextStyle, Tx, col, el, row, text, tok};
use serde_json::{Value, json};
use std::{collections::HashMap, time::Duration};

#[derive(Default)]
pub struct Terminal {
    workspace: String,
    id: String,
    sessions: Vec<String>,
    screen: String,
    revision: Option<u64>,
    history: usize,
    scroll: usize,
    cols: u16,
    rows: u16,
    desired: (u16, u16),
    exited: bool,
    pending: HashMap<String, String>,
    queued: String,
    status: String,
}
impl Terminal {
    pub(crate) fn expects(&self, v: &Value) -> bool {
        v["ticket"]
            .as_str()
            .is_some_and(|t| self.pending.contains_key(t))
    }
    pub(crate) fn attached(&self) -> bool {
        !self.id.is_empty() || !self.pending.is_empty()
    }
    pub fn view(&self, _: &mut Cx<Workspace>) -> El {
        let mut pane = col()
            .grow(1.)
            .min_w(0.)
            .min_h(0.)
            .w_full()
            .padding(6.)
            .gap(4.);
        let mut bar = row()
            .w_full()
            .center_y()
            .gap(5.)
            .child(text("Terminal").font(tok::type_::LABEL).grow(1.));
        if self.id.is_empty() {
            bar = bar
                .child(
                    control("New terminal", "terminal-new")
                        .disabled(self.busy("open"))
                        .on_press(|s: &mut Workspace| open(s, "open")),
                )
                .child(
                    control("Reconnect", "terminal-list")
                        .on_press(|s: &mut Workspace| open(s, "list")),
                );
            pane = pane.child(bar);
            for (i, id) in self.sessions.iter().enumerate() {
                let id = id.clone();
                pane = pane.child(
                    control(
                        &format!("Terminal {}", i + 1),
                        &format!("terminal-resume/{id}"),
                    )
                    .on_press(move |s: &mut Workspace| {
                        s.terminal.attach(id.clone());
                    }),
                );
            }
        } else {
            bar = bar
                .child(
                    control("Page up", "terminal-page-up")
                        .disabled(self.scroll >= self.history)
                        .on_press(|s: &mut Workspace| s.terminal.page(true)),
                )
                .child(
                    control("Page down", "terminal-page-down")
                        .disabled(self.scroll == 0)
                        .on_press(|s: &mut Workspace| s.terminal.page(false)),
                )
                .child(
                    control("Disconnect", "terminal-detach")
                        .on_press(|s: &mut Workspace| s.terminal.detach()),
                )
                .child(
                    control("End terminal", "terminal-close").on_press(|s: &mut Workspace| {
                        let req = s.terminal.request("close", json!({}));
                        s.terminal_request(req);
                    }),
                );
            let live = el()
                .key("terminal-screen")
                .role("textbox")
                .label("Interactive terminal")
                .focusable(true)
                .w_full()
                .grow(1.)
                .min_h(0.)
                .padding(6.)
                .fill(crate::appearance::palette().bg)
                .child(
                    text(&self.screen)
                        .font(TextStyle::new(12., 400.).lh(16.).mono())
                        .color(crate::appearance::palette().text),
                )
                .on_layout_tx(|s: &mut Workspace, rect, _| {
                    // The terminal's font has fixed cell metrics. PTY resize also notifies fullscreen terminal applications.
                    let char_width =
                        rune::text::advance("M", TextStyle::new(12., 400.).lh(16.).mono());
                    s.terminal.desired = (
                        (((rect[3] - 12.) / 16.).floor() as u16).clamp(2, 200),
                        (((rect[2] - 12.) / char_width).floor() as u16).clamp(8, 500),
                    );
                })
                .on_press_tx(|_: &mut Workspace, tx| tx.focus("terminal-screen", false))
                .on_key_preview(|s: &mut Workspace, ev, _| s.terminal.key(ev))
                .on_paste(|s: &mut Workspace, paste, _| s.terminal.queue(paste));
            pane = pane.child(bar).child(live);
        }
        if !self.status.is_empty() {
            pane = pane.child(
                text(&self.status)
                    .font(tok::type_::LABEL)
                    .color(crate::appearance::palette().text_secondary),
            );
        }
        pane
    }

    pub fn receive(&mut self, res: Value) {
        let op = res["op"].as_str().unwrap_or_default();
        let ticket = res["ticket"].as_str().unwrap_or_default();
        if !ticket.is_empty() && self.pending.remove(ticket).is_none() {
            return;
        }
        if let Some(err) = res["error"].as_str() {
            self.status = err.into();
            if ticket.is_empty() {
                self.pending.clear();
            }
            if matches!(op, "wait" | "read") {
                self.detach();
                self.status = err.into();
            }
            return;
        }
        let value = &res["value"];
        match op {
            "open" => {
                if let Some(id) = value["id"].as_str() {
                    self.attach(id.into());
                }
            }
            "list" => {
                self.sessions = value
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect();
                self.status = if self.sessions.is_empty() {
                    "No terminals are running in this workspace.".into()
                } else {
                    String::new()
                };
            }
            "close" => {
                self.detach();
                self.status = "Terminal ended".into();
            }
            "read" | "wait" if !value.is_null() => {
                self.revision = value["revision"].as_u64();
                self.screen = value["text"].as_str().unwrap_or_default().into();
                self.rows = value["rows"].as_u64().unwrap_or(24) as u16;
                self.cols = value["cols"].as_u64().unwrap_or(80) as u16;
                self.history = value["history"].as_u64().unwrap_or(0) as usize;
                self.scroll = value["scroll"].as_u64().unwrap_or(0) as usize;
                self.exited = value["exited"] == true;
                if self.exited {
                    self.status = format!("Process exited ({})", value["exitCode"]);
                }
            }
            "resize" => {
                self.revision = None;
            }
            _ => (),
        }
    }
    pub fn tick(&mut self, tx: &mut Tx) -> Option<Value> {
        if self.id.is_empty() {
            return None;
        }
        if !self.queued.is_empty() && !self.busy("input") && !self.exited {
            let text = std::mem::take(&mut self.queued);
            return Some(self.request("input", json!({"text":text})));
        }
        if self.desired.0 > 0
            && self.desired != (self.rows, self.cols)
            && !self.busy("resize")
            && !self.exited
        {
            (self.rows, self.cols) = self.desired;
            return Some(self.request("resize", json!({"rows":self.rows,"cols":self.cols})));
        }
        if self.busy("read") || self.busy("wait") {
            return None;
        }
        if self.exited && self.revision.is_some() {
            return None;
        }
        if self.scroll > 0 && self.revision.is_some() {
            return None;
        }
        tx.wake_after(Duration::from_millis(100));
        let op = if self.revision.is_none() || self.scroll > 0 {
            "read"
        } else {
            "wait"
        };
        Some(self.request(op, json!({"after":self.revision,"scroll":self.scroll})))
    }
    fn key(&mut self, ev: &KeyEvent) -> bool {
        if self.exited {
            return false;
        }
        if ev.mods.ctrl && !ev.mods.alt {
            let c = match &ev.key {
                Key::Command(c) => Some(*c),
                Key::Text(s) if s.len() == 1 => s.chars().next(),
                _ => None,
            };
            if let Some(c) = c.filter(|c| c.is_ascii_alphabetic()) {
                self.queue(&((c.to_ascii_uppercase() as u8 - 64) as char).to_string());
                return true;
            }
        }
        let data = match &ev.key {
            Key::Text(v) if !ev.mods.cmd && !ev.mods.logo => v.as_str(),
            Key::Enter => "\r",
            Key::Backspace => "\x7f",
            Key::Delete => "\x1b[3~",
            Key::Tab => "\t",
            Key::Escape => "\x1b",
            Key::Up => "\x1b[A",
            Key::Down => "\x1b[B",
            Key::Left => "\x1b[D",
            Key::Right => "\x1b[C",
            Key::Home => "\x1b[H",
            Key::End => "\x1b[F",
            Key::PageUp => "\x1b[5~",
            Key::PageDown => "\x1b[6~",
            _ => return false,
        };
        self.queue(data);
        true
    }
    fn page(&mut self, up: bool) {
        let n = usize::from(self.rows.saturating_sub(1));
        self.scroll = if up {
            (self.scroll + n).min(self.history)
        } else {
            self.scroll.saturating_sub(n)
        };
        self.revision = None;
    }
    fn queue(&mut self, data: &str) {
        if self.queued.len() + data.len() > 64 * 1024 {
            self.status = "Terminal input exceeds 64 KiB".into();
            return;
        }
        self.queued.push_str(data);
        self.scroll = 0;
    }
    fn busy(&self, op: &str) -> bool {
        self.pending.values().any(|v| v == op)
    }
    fn request(&mut self, op: &str, mut payload: Value) -> Value {
        let ticket = uuid::Uuid::new_v4().to_string();
        self.pending.insert(ticket.clone(), op.into());
        payload["op"] = json!(op);
        payload["workspace"] = json!(self.workspace);
        payload["ticket"] = json!(ticket);
        payload["id"] = json!(self.id);
        payload
    }
    fn attach(&mut self, id: String) {
        let workspace = self.workspace.clone();
        *self = Self {
            workspace,
            id,
            ..Default::default()
        };
    }
    fn detach(&mut self) {
        let workspace = self.workspace.clone();
        *self = Self {
            workspace,
            ..Default::default()
        };
    }
}
pub(crate) fn open_at(s: &mut Workspace, directory: &str) {
    s.terminal_panel = true;
    open_in(s, "open", directory);
}
fn open(s: &mut Workspace, op: &str) {
    open_in(s, op, "");
}
fn open_in(s: &mut Workspace, op: &str, directory: &str) {
    let Some((grant, root)) = s.editor.grant() else {
        s.terminal.status = "Open a folder in the editor first.".into();
        return;
    };
    s.terminal.workspace = grant.into();
    let req = s.terminal.request(
        op,
        json!({"root":root,"rows":24,"cols":80,"directory":directory}),
    );
    s.terminal_request(req);
}
fn control(label: &str, key: &str) -> El {
    let p = crate::appearance::palette();
    el().key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .center()
        .h(26.)
        .px(7.)
        .radius(5.)
        .fill(p.control_off)
        .child(text(label.to_owned()).font(tok::type_::LABEL).color(p.text))
}
