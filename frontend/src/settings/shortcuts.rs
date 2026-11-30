//! The editable rows and window-wide dispatcher share this shortcut table.
use super::{Workspace, button, kit};
use rune::{
    El, Key, KeyEvent, KeyPlatform, ScrollSpec, TextEdit, TextStyle, col, row, text, text_input,
    tok,
};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Global {
    Palette,
    Selection,
    Settings,
    Open,
    New,
}
const GLOBALS: &[(Global, &str, &str, &[&str])] = &[
    (
        Global::Palette,
        "palette",
        "Command palette",
        &["k", "shift+p"],
    ),
    (Global::Settings, "settings", "Open settings", &[","]),
    (
        Global::Selection,
        "selection",
        "Add editor selection to chat",
        &["shift+l"],
    ),
    (Global::Open, "open", "Open file by name", &["p"]),
    (Global::New, "new", "New task", &["n"]),
];
type Bindings = BTreeMap<String, String>;
const FILE: &str = "shortcuts.json";
pub(crate) struct Shortcuts {
    bindings: Bindings,
    filter: TextEdit,
    recording: Option<&'static str>,
    notice: String,
}
impl Default for Shortcuts {
    fn default() -> Self {
        #[cfg(target_arch = "wasm32")]
        let saved = web_sys::window()
            .and_then(|w| w.local_storage().ok().flatten())
            .and_then(|s| s.get_item(FILE).ok().flatten());
        #[cfg(not(target_arch = "wasm32"))]
        let saved = code_one_protocol::profile()
            .ok()
            .and_then(|p| std::fs::read_to_string(p.join(FILE)).ok());
        let bindings = saved
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self {
            bindings,
            filter: TextEdit::default(),
            recording: None,
            notice: String::new(),
        }
    }
}
fn save(bindings: &Bindings) -> Result<(), String> {
    let data = serde_json::to_string(bindings).map_err(|e| e.to_string())?;
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|w| w.local_storage().ok().flatten())
            .ok_or("Browser shortcut storage is unavailable")?
            .set_item(FILE, &data)
            .map_err(|_| "Could not save shortcuts".into())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::io::Write;
        let write = || -> std::io::Result<()> {
            let p = code_one_protocol::profile()?;
            std::fs::create_dir_all(&p)?;
            let mut file = tempfile::NamedTempFile::new_in(&p)?;
            file.write_all(data.as_bytes())?;
            file.persist(p.join(FILE))?;
            Ok(())
        };
        write().map_err(|e| e.to_string())
    }
}
fn display(binding: &str) -> String {
    let primary = if KeyPlatform::current() == KeyPlatform::Mac {
        "Cmd"
    } else {
        "Ctrl"
    };
    let (shift, key) = binding
        .strip_prefix("shift+")
        .map_or(("", binding), |k| ("Shift+", k));
    format!("{primary}+{shift}{}", key.to_ascii_uppercase())
}
fn stroke(ev: &KeyEvent) -> Option<String> {
    if !ev.mods.primary() || ev.mods.alt {
        return None;
    }
    let c = match &ev.key {
        Key::Command(c) => *c,
        Key::Text(t) if t.len() == 1 => t.as_bytes()[0] as char,
        _ => return None,
    };
    (c.is_ascii_alphanumeric() || c == ',').then(|| {
        format!(
            "{}{}",
            if ev.mods.shift { "shift+" } else { "" },
            c.to_ascii_lowercase()
        )
    })
}
fn reserved(key: &str) -> bool {
    const RESERVED: &[&str] = &[
        "a", "c", "f", "g", "h", "m", "q", "r", "s", "t", "u", "v", "w", "x", "y", "z", "shift+s",
        "shift+v", "shift+w", "shift+z",
    ];
    RESERVED.contains(&key)
}
impl Shortcuts {
    pub(super) fn cancel_recording(&mut self) {
        self.recording = None;
        self.notice.clear();
    }
    pub(super) fn leave_page(&mut self) {
        self.cancel_recording();
        self.filter.clear();
    }
    fn keys<'a>(&'a self, id: &str, defaults: &'a [&'a str]) -> impl Iterator<Item = &'a str> {
        let stored = self.bindings.get(id);
        defaults
            .iter()
            .copied()
            .filter(move |_| stored.is_none())
            .chain(stored.map(String::as_str).filter(|s| !s.is_empty()))
    }
    pub(crate) fn action(&self, ev: &KeyEvent) -> Option<Global> {
        let key = stroke(ev)?;
        GLOBALS
            .iter()
            .find(|(_, id, _, defs)| self.keys(id, defs).any(|k| k == key))
            .map(|r| r.0)
    }
    fn apply(&mut self, next: Bindings) {
        match save(&next) {
            Ok(()) => {
                self.bindings = next;
                self.notice.clear();
                self.recording = None;
            }
            Err(e) => self.notice = e,
        }
    }
    pub(crate) fn record(&mut self, ev: &KeyEvent) -> bool {
        let Some(id) = self.recording else {
            return false;
        };
        if matches!(ev.key, Key::Modifier { .. }) {
            return true;
        }
        if ev.key == Key::Escape {
            self.recording = None;
            self.notice.clear();
            return true;
        }
        let plain =
            !ev.mods.primary() && !ev.mods.ctrl && !ev.mods.logo && !ev.mods.alt && !ev.mods.shift;
        let key = if plain && matches!(ev.key, Key::Backspace | Key::Delete) {
            String::new()
        } else {
            let Some(key) = stroke(ev) else {
                self.notice =
                    "Use the primary modifier with a letter, number or comma. Shift is optional."
                        .into();
                return true;
            };
            if reserved(&key) {
                self.notice = format!(
                    "{} is reserved for editing or system commands.",
                    display(&key)
                );
                return true;
            }
            if let Some((_, _, label, _)) = GLOBALS.iter().find(|(_, other, _, defs)| {
                *other != id && self.keys(other, defs).any(|k| k == key)
            }) {
                self.notice = format!("{} is assigned to {label}.", display(&key));
                return true;
            }
            key
        };
        let mut next = self.bindings.clone();
        next.insert(id.into(), key);
        self.apply(next);
        true
    }
}

const FIXED: &[(&str, &[(&str, &str)])] = &[
    (
        "Composer",
        &[
            ("Send prompt", "Enter"),
            ("Insert a new line", "Shift+Enter"),
            ("Attach a text file", "Mod+U"),
            ("Recall a prompt from an empty composer", "↑"),
            ("Search prompt history", "Shift+↑"),
            ("Browse suggestions or history matches", "↑ / ↓"),
            ("Accept the selected suggestion", "Tab / Enter"),
            ("Dismiss suggestions or history", "Esc"),
            ("Stop a running response", "Esc / Ctrl+G"),
        ],
    ),
    (
        "File editor",
        &[
            ("Save file", "Mod+S"),
            ("Save a copy", "Mod+Shift+S"),
            ("Find in file", "Mod+F"),
            ("Scroll to start or end of file", "Mod+Home / Mod+End"),
            ("Undo grouped edits", "Mod+Z"),
            ("Redo edits", "Mod+Shift+Z / Ctrl+Y"),
            ("Insert four spaces or accept an inline suggestion", "Tab"),
            ("Insert an indented line", "Enter"),
            ("Dismiss an inline suggestion", "Esc"),
        ],
    ),
    (
        "Conversation",
        &[
            ("Find in the open conversation", "Mod+F"),
            ("Next or previous occurrence", "Enter / Shift+Enter"),
        ],
    ),
    (
        "Find and replace",
        &[
            ("Find next or replace the current match", "Enter"),
            ("Close find", "Esc"),
        ],
    ),
    (
        "Notebook cell",
        &[
            (
                "Run code or render Markdown in place",
                "Ctrl+Enter / Mod+Enter",
            ),
            ("Run and move to the next cell", "Shift+Enter"),
            ("Run and insert a code cell below", "Alt+Enter"),
        ],
    ),
    (
        "Notebook code cell",
        &[
            ("Request a kernel completion", "Ctrl+Space"),
            ("Choose completion", "↑ / ↓"),
            ("Accept completion", "Tab / Enter"),
            ("Dismiss completions", "Esc"),
        ],
    ),
    (
        "Command palette",
        &[
            ("Choose command", "↑ / ↓"),
            ("Run selected command", "Enter"),
        ],
    ),
    (
        "File explorer",
        &[
            ("Open a filtered file", "Enter"),
            ("Clear the file filter", "Esc"),
            ("Confirm a file operation", "Enter"),
            ("Cancel a file operation", "Esc"),
        ],
    ),
    (
        "Agent panel divider",
        &[("Adjust panel width while divider is focused", "← / →")],
    ),
];
fn row_entry(label: &str, keys: El) -> El {
    let k = kit();
    row()
        .w_full()
        .min_h(38.)
        .center_y()
        .gap(12.)
        .border_sides([0., 0., 1., 0.], k.c.border_muted)
        .child(
            text(label)
                .font(TextStyle::new(13., 440.))
                .color(k.c.text_base)
                .grow(1.)
                .min_w(0.)
                .wrap(),
        )
        .child(keys)
}
pub(super) fn view(s: &Workspace) -> El {
    let k = kit();
    let state = &s.shortcuts;
    let mut body = col()
        .key("settings-shortcuts-page")
        .w_full()
        .h_full()
        .gap(12.)
        .scroll(ScrollSpec::default());
    body = body.child(
        row()
            .center_y()
            .w_full()
            .gap(6.)
            .child(
                text("Keyboard shortcuts")
                    .font(TextStyle::new(20., 560.))
                    .color(k.c.text_base)
                    .grow(1.),
            )
            .child(
                button("Reset to defaults", "settings-shortcuts-reset")
                    .disabled(state.bindings.is_empty())
                    .on_press(|s: &mut Workspace| s.shortcuts.apply(Bindings::new())),
            ),
    );
    body = body.child(
        text_input(&state.filter, tok::type_::BODY)
            .key("settings-shortcuts-search")
            .label("Search shortcuts")
            .placeholder("Search shortcuts", k.c.text_faint)
            .single_line()
            .w_full()
            .h(32.)
            .px(8.)
            .radius(5.)
            .fill(k.c.layer_02)
            .color(k.c.text_base)
            .on_edit(|s: &mut Workspace| &mut s.shortcuts.filter)
            .on_focus_change(|s: &mut Workspace, focused, _| {
                if focused {
                    s.shortcuts.cancel_recording();
                }
            }),
    );
    if !state.notice.is_empty() {
        body = body.child(
            text(&state.notice)
                .font(tok::type_::BODY)
                .color(k.c.text_muted)
                .wrap(),
        );
    }
    let query = state.filter.text.trim().to_ascii_lowercase();
    let matches = |group: &str, name: &str, keys: &str| {
        [group, name, keys]
            .iter()
            .any(|v| v.to_ascii_lowercase().contains(&query))
    };
    let mut any = false;
    let mut title = |b: El, label: &str| {
        any = true;
        b.child(
            text(label)
                .font(TextStyle::new(14., 560.))
                .color(k.c.text_base)
                .pt(8.),
        )
    };
    let mut group = true;
    for &(_, id, label, defs) in GLOBALS {
        let keys = state
            .keys(id, defs)
            .map(display)
            .collect::<Vec<_>>()
            .join(" / ");
        let keys = if keys.is_empty() {
            "Unassigned".into()
        } else {
            keys
        };
        if !matches("Window-wide", label, &keys) {
            continue;
        }
        if group {
            body = title(body, "Window-wide");
            group = false;
        }
        let capturing = state.recording == Some(id);
        let key = format!("shortcut-record-{id}");
        let control = button(
            if capturing {
                "Press shortcut…"
            } else {
                &keys
            },
            &key,
        )
        .label(format!("Change shortcut for {label}"))
        .on_press_tx(move |s: &mut Workspace, tx| {
            s.shortcuts.recording = (s.shortcuts.recording != Some(id)).then_some(id);
            s.shortcuts.notice = if s.shortcuts.recording.is_some() {
                format!("Press a shortcut for {label}. Esc cancels. Delete clears it.")
            } else {
                String::new()
            };
            tx.focus(&key, false);
        });
        body = body.child(row_entry(label, control));
    }
    let primary = if KeyPlatform::current() == KeyPlatform::Mac {
        "Cmd"
    } else {
        "Ctrl"
    };
    for &(group, rows) in FIXED {
        let mut first = true;
        for &(name, template) in rows {
            let keys = template.replace("Mod", primary);
            if !matches(group, name, &keys) {
                continue;
            }
            if first {
                body = title(body, group);
                first = false;
            }
            body = body.child(row_entry(
                name,
                text(keys)
                    .font(TextStyle::new(13., 530.))
                    .color(k.c.text_muted),
            ));
        }
    }
    if !any {
        body = body.child(text("No matching shortcuts").color(k.c.text_muted));
    }
    body
}
