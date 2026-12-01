//! New-session project, checked-out branch and separator-aware path.
use crate::{Workspace, appearance::kit};
use code_one_protocol::tasks::{Checkout, Command, Reply};
use rune::{El, TextStyle, col, icon, row, text};
use rune_theme_opencode::icons;
const FONT: TextStyle = TextStyle::new(13., 440.).lh(20.).tracking(-0.04);
#[derive(Default)]
pub(super) struct Location {
    project: Option<String>,
    loading: Option<String>,
    discard_loading: bool,
    next: f64,
    folders: Vec<Checkout>,
    pub(super) choice: Option<String>,
    menu: bool,
    used: Option<bool>,
}
impl Location {
    pub(super) fn invalidate(&mut self) {
        self.next = 0.;
        self.discard_loading = self.loading.is_some();
        self.folders.clear();
        self.menu = false;
    }
    pub(super) fn forget_choice(&mut self) {
        self.choice = None;
        self.menu = false;
    }
}
fn project(s: &Workspace) -> Option<String> {
    s.current
        .as_ref()
        .map_or_else(|| s.projects.selected(), |c| c.task.project.clone())
}
const USED: &str = "worktree-picker-used";
fn used() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|w| w.local_storage().ok().flatten())
            .and_then(|s| s.get_item(USED).ok().flatten())
            .as_deref()
            == Some("1")
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        code_one_protocol::profile().is_ok_and(|p| p.join(USED).is_file())
    }
}
fn mark_used(s: &mut Workspace) {
    if s.location.used == Some(true) {
        return;
    }
    s.location.used = Some(true);
    #[cfg(target_arch = "wasm32")]
    if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        let _ = storage.set_item(USED, "1");
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Ok(profile) = code_one_protocol::profile() {
        let _ = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(profile.join(USED));
    }
}
pub(super) fn tick(s: &mut Workspace) {
    if !s.starting() || s.settings.is_some() || s.editor_layout && !s.panel_open() {
        return;
    }
    let project = project(s);
    if s.location.project != project {
        s.location.invalidate();
        s.location.project = project.clone();
    }
    let Some(project) = project else { return };
    if s.projects.primary_path(Some(&project)).is_none()
        || s.location.loading.is_some()
        || s.now < s.location.next
    {
        return;
    }
    s.location.used.get_or_insert_with(used);
    s.location.loading = Some(project.clone());
    s.location.next = s.now + 20.;
    s.send_command(Command::Checkouts { project }, false);
}
pub(super) fn receive(s: &mut Workspace, project: &str, result: Result<Reply, String>) {
    s.location.loading = None;
    if !std::mem::take(&mut s.location.discard_loading)
        && s.location.project.as_deref() == Some(project)
    {
        s.location.folders = match result {
            Ok(Reply::Checkouts(rows)) => rows,
            _ => vec![],
        };
    }
}
pub(super) fn trigger(key: &str, label: &str) -> El {
    let p = &kit().c;
    row()
        .key(key)
        .role("button")
        .label(label)
        .help(label)
        .focusable(true)
        .press_on_return()
        .focus_ring(1., -1., p.border_focus)
        .hover_group_focus()
        .h(28.)
        .pl(6.)
        .pr(8.)
        .gap(6.)
        .center_y()
        .radius(4.)
        .shrink()
        .min_w(0.)
        .hover(p.hover)
        .press(p.pressed)
}
pub(super) fn caption(label: &str) -> El {
    text(label)
        .font(FONT)
        .color(kit().c.text_muted)
        .group_color(kit().c.text_base)
        .shrink()
        .min_w(0.)
        .truncate_fade()
}
fn set(s: &mut Workspace, folder: Option<String>) {
    if folder.is_some() {
        mark_used(s);
    }
    s.location.menu = false;
    if let Some(c) = &s.current {
        if c.task.parked {
            s.request(Command::DraftCheckout {
                id: c.task.id.clone(),
                previous: c.checkout.clone(),
                folder,
            });
        }
    } else {
        s.location.choice = folder;
    }
}
fn branch(s: &Workspace, selected: Option<&str>, active: Option<&Checkout>) -> El {
    let p = &kit().c;
    let name = active
        .and_then(|x| x.branch.as_deref())
        .unwrap_or("Folder unavailable");
    let mut control = col().w_fit().shrink().min_w(0.).max_w(220.).child(
        trigger("location-branch", "Choose worktree")
            .disabled(s.busy)
            .on_press(|s: &mut Workspace| s.location.menu = !s.location.menu)
            .child(icon(&icons::BRANCH, 16.).color(p.icon_muted))
            .child(caption(name))
            .children((s.location.used == Some(false)).then(|| {
                rune::el()
                    .key("worktree-picker-dot")
                    .size(6., 6.)
                    .radius(3.)
                    .fill(p.icon_accent)
                    .a11y_hidden()
            })),
    );
    if s.location.menu {
        let mut menu = crate::composer::menu("location-branch", 260.)
            .max_h(260.)
            .scroll(rune::ScrollSpec::default())
            .role("menu")
            .modal(true, |s: &mut Workspace| s.location.menu = false)
            .focus_return("location-branch");
        for (index, folder) in s.location.folders.iter().enumerate() {
            let id = Some(folder.id.clone());
            let label = folder.branch.as_deref().unwrap_or("Project default");
            let picked = id.as_deref() == selected || index == 0 && selected.is_none();
            menu = menu.child(
                crate::composer::choice(label, &format!("checkout-{}", folder.id), picked)
                    .help(folder.path.clone())
                    .on_press(move |s: &mut Workspace| {
                        if picked {
                            s.location.menu = false;
                        } else {
                            set(s, id.clone());
                        }
                    }),
            );
        }
        if s.location.folders.is_empty() && selected.is_some() {
            menu = menu.child(
                crate::composer::option("Use project default", "use-project-location")
                    .on_press(|s: &mut Workspace| set(s, None)),
            );
        }
        control = control.child(menu);
    }
    control
}
pub(super) fn view(s: &Workspace) -> El {
    let id = project(s);
    let selected = s
        .current
        .as_ref()
        .map_or(s.location.choice.as_deref(), |c| c.checkout.as_deref());
    let folders = if id.is_some()
        && id == s.location.project
        && s.projects.primary_path(id.as_deref()).is_some()
    {
        s.location.folders.as_slice()
    } else {
        &[]
    };
    let active = match selected {
        Some(id) => folders.iter().find(|f| f.id == id),
        None => folders.first(),
    };
    let p = &kit().c;
    let pickers = row()
        .shrink()
        .min_w(0.)
        .py(6.)
        .center_y()
        .child(s.projects.selector(id.as_deref()))
        .children(
            (selected.is_some() || active.is_some_and(|f| f.branch.is_some()))
                .then(|| branch(s, selected, active)),
        )
        .child(
            trigger("start-in-folder", "Start in folder")
                .child(icon(&icons::FOLDER, 16.).color(p.icon_muted))
                .on_press(|s: &mut Workspace| {
                    s.projects_request(serde_json::json!({"action":"projects.start_in_folder"}))
                }),
        );
    let mut row = row()
        .key("prompt-location")
        .w_full()
        .min_h(36.)
        .pl(8.)
        .pr(6.)
        .gap(12.)
        .center_y()
        .child(pickers);
    let wide =
        rune::memo::layout_with("agent-conversation-panel", |r| r[2] > 560.).unwrap_or(false);
    if wide {
        if let Some(folder) = active {
            row = row.child(path(&folder.path));
        }
    } else if !s.editor_layout {
        row = row.justify_center()
    }
    row
}
fn path(full: &str) -> El {
    let room = rune::memo::layout_with("location-path", |r| r[2] - 6.).unwrap_or(0.);
    let row_width = rune::memo::layout_with("prompt-location", |r| r[2]).unwrap_or(0.);
    let (shown, min) = fit(full, room);
    row()
        .key("location-path")
        .grow(1.)
        .shrink()
        .min_w((row_width * 0.5).min(min.ceil() + 6.))
        .pr(6.)
        .justify_end()
        .center_y()
        .dir(rune::Direction::Ltr)
        .child(
            text(shown)
                .font(FONT)
                .color(kit().c.text_faint)
                .truncate_head()
                .help(full),
        )
}
fn fit(value: &str, width: f32) -> (String, f32) {
    let measure = |s: &str| rune::text::measure(s, &[], FONT, None).0;
    let separator = if value.contains('/') { "/" } else { "\\" };
    let parts = value.split(separator).collect::<Vec<_>>();
    let first = if parts.first() == Some(&"") { 2 } else { 1 };
    let n = parts.len();
    if n <= first + 2 {
        return (value.to_owned(), measure(value));
    }
    let cut = |k: usize| {
        parts[..k]
            .iter()
            .copied()
            .chain(["…"])
            .chain(parts[n - 2..].iter().copied())
            .collect::<Vec<_>>()
            .join(separator)
    };
    let short = cut(first);
    let minimum = measure(&short);
    if width <= 0. || measure(value) <= width {
        return (value.to_owned(), minimum);
    }
    if minimum >= width {
        return (short, minimum);
    }
    let (mut lo, mut hi) = (first, n - 3);
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if measure(&cut(mid)) <= width {
            lo = mid
        } else {
            hi = mid - 1
        }
    }
    (cut(lo), minimum)
}
