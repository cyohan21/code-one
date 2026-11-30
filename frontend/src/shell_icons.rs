use rune::{El, Icon, el, icon, tok};

pub const ARCHIVE: Icon = Icon {
    name: "archive",
    view: 20.,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"><rect x="2.5" y="3.5" width="15" height="4" rx="1"/><path d="M4 7.5v8a1 1 0 0 0 1 1h10a1 1 0 0 0 1-1v-8M8 10.5h4"/></g>"#,
};
pub const PANEL: Icon = Icon {
    name: "agent-panel",
    view: 20.,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.4"><rect x="2" y="3.2" width="16" height="13.6" rx="2"/><path d="M12 3.2v13.6"/></g>"#,
};
pub const SEND: Icon = Icon {
    name: "send",
    view: 20.,
    body: r#"<path d="M10 16V4m-5 5 5-5 5 5" stroke="currentColor" stroke-width="1.7" fill="none" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
pub const SETTINGS: Icon = Icon {
    name: "settings",
    view: 20.,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"><path d="m8 2-.5 2.1-1.3.8-2.1-.6-2 3.4 1.6 1.5v1.6l-1.6 1.5 2 3.4 2.1-.6 1.3.8L8 18h4l.5-2.1 1.3-.8 2.1.6 2-3.4-1.6-1.5V9.2l1.6-1.5-2-3.4-2.1.6-1.3-.8L12 2z"/><circle cx="10" cy="10" r="2.8"/></g>"#,
};

pub fn control(glyph: &'static Icon, label: &str, key: &str) -> El {
    let p = tok::theme(true);
    el().key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .size(32., 32.)
        .center()
        .radius(6.)
        .child(icon(glyph, 18.).color(p.text))
}
