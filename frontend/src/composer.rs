mod context;
pub(crate) mod history;
pub(crate) mod mentions;
use crate::{Workspace, appearance::kit, settings::Page, shell::button};
pub(crate) use context::PickedText;
use rune::{
    Align, Color, Cx, El, Key, KeyEvent, ScrollSpec, Side, Span, TextStyle, Tx, col, el, icon, row,
    text, text_input,
};
use rune_theme_opencode::icons;
const FONT: TextStyle = TextStyle::new(13., 440.).lh(20.);
use code_one_protocol::mentions::MAX_BYTES as MAX_DRAFT;

const COMMANDS: &[(&str, Page)] = &[
    ("/automation", Page::Automations),
    ("/skills", Page::Skills),
    ("/projects", Page::Projects),
    ("/usage", Page::Usage),
    ("/settings", Page::General),
    ("/archive", Page::Archive),
];
pub fn execute(s: &mut Workspace) -> bool {
    if let Some((_, page)) = COMMANDS
        .iter()
        .find(|(cmd, _)| *cmd == s.composer.text.trim())
    {
        s.composer.clear();
        s.open_settings(*page);
        return true;
    }
    false
}
pub fn spans(s: &Workspace) -> Vec<Span> {
    let mut spans = Vec::new();
    let text = &history::field(s).text;
    for (start, word) in tokens(text) {
        let color = if word.starts_with("${")
            && word.ends_with('}')
            && s.skill_names.iter().any(|n| n == &word[2..word.len() - 1])
        {
            Color::p3(0.92, 0.73, 0.30)
        } else if COMMANDS.iter().any(|(name, _)| *name == word) {
            Color::p3(0.48, 0.74, 1.)
        } else {
            continue;
        };
        spans.push(Span {
            start: start as u32,
            end: (start + word.len()) as u32,
            color: Some(color),
            ..Default::default()
        });
    }
    spans
}
fn tokens(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.split_whitespace()
        .map(move |w| (w.as_ptr() as usize - text.as_ptr() as usize, w))
}
#[derive(Default)]
pub(crate) struct Suggestions {
    index: usize,
    dismissed: Option<(usize, String)>,
}

fn choices(s: &Workspace) -> Option<(usize, Vec<String>)> {
    if history::active(s) || s.composer.is_composing() || s.composer.anchor != s.composer.focus {
        return None;
    }
    let cursor = s.composer.focus;
    let before = s.composer.text.get(..cursor)?;
    let token = before.rsplit(char::is_whitespace).next()?;
    let start = cursor - token.len();
    if s.composer_options
        .dismissed
        .as_ref()
        .is_some_and(|(i, t)| *i == start && t == token)
    {
        return None;
    }
    let options: Vec<String> = if let Some(query) = token.strip_prefix('$') {
        if query.ends_with('}') {
            return None;
        }
        let query = query.trim_start_matches('{').to_lowercase();
        s.skill_names
            .iter()
            .filter(|n| n.to_lowercase().contains(&query))
            .take(10)
            .map(|n| format!("${{{n}}}"))
            .collect()
    } else if token.starts_with('/') {
        COMMANDS
            .iter()
            .filter(|(n, _)| n.starts_with(token))
            .map(|(n, _)| n.to_string())
            .collect()
    } else {
        mentions::options(s, token.strip_prefix('@')?)
    };
    (!options.is_empty()).then_some((start, options))
}

fn choose(s: &mut Workspace, choice: &str, tx: &mut Tx) {
    let Some((start, options)) = choices(s) else {
        return;
    };
    if !options.iter().any(|item| item == choice) {
        return;
    }
    if choice.starts_with('@') {
        mentions::choose(s, choice, start);
        tx.focus("composer", false);
        return;
    }
    let insert = format!("{choice} ");
    s.composer.set_selection(start, s.composer.focus);
    s.composer.insert(&insert);
    s.composer_options = Suggestions::default();
    tx.focus("composer", false);
}

fn key(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if history::field(s).is_composing() {
        return false;
    }
    if history::active(s) && history::key(s, ev, tx) {
        return true;
    }
    if ev.is_command('u') && !ev.mods.shift && !ev.mods.alt {
        context::pick(s, tx);
        return true;
    }
    if let Some((start, options)) = choices(s)
        && !ev.mods.shift
        && !ev.mods.cmd
        && !ev.mods.ctrl
        && !ev.mods.alt
    {
        let len = options.len();
        let index = s.composer_options.index.min(len - 1);
        match ev.key {
            Key::Down => s.composer_options.index = (index + 1) % len,
            Key::Up => s.composer_options.index = (index + len - 1) % len,
            Key::Tab | Key::Enter => choose(s, &options[index], tx),
            Key::Escape => {
                s.composer_options.dismissed =
                    Some((start, s.composer.text[start..s.composer.focus].into()))
            }
            _ => return false,
        }
        return true;
    }
    if matches!(ev.key, Key::Enter | Key::Tab)
        && !ev.mods.shift
        && !ev.mods.cmd
        && !ev.mods.ctrl
        && !ev.mods.alt
        && mentions::choose_when_ready(s)
    {
        return true;
    }
    if !history::active(s) && history::key(s, ev, tx) {
        return true;
    }
    if s.running() && (ev.key == Key::Escape || (ev.mods.ctrl && ev.is_command('g'))) {
        stop(s);
        return true;
    }
    false
}

pub(super) fn option(label: &str, key: &str) -> El {
    let p = &kit().c;
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .h(28.)
        .w_full()
        .px(8.)
        .center_y()
        .radius(5.)
        .hover(p.hover)
        .press(p.pressed)
        .child(
            text(label.to_owned())
                .font(FONT)
                .color(p.text_base)
                .truncate_fade(),
        )
}
pub(super) fn menu(anchor: &str, width: f32) -> El {
    let k = kit();
    k.elevate(
        col()
            .key(format!("{anchor}-menu"))
            .w(width)
            .padding(6.)
            .gap(2.)
            .radius(10.)
            .fill(k.c.layer_01)
            .anchored_fit(anchor, Side::Top, Align::Start, 6.),
        &k.elevation.floating,
    )
}
pub(super) fn picker(key: &str, prefix: Option<&str>, title: &str) -> El {
    let p = &kit().c;
    row()
        .key(key)
        .role("button")
        .label(title)
        .focusable(true)
        .h(28.)
        .pl(11.)
        .pr(7.)
        .gap(4.)
        .shrink()
        .min_w(0.)
        .center_y()
        .radius(6.)
        .hover(p.hover)
        .press(p.pressed)
        .children(prefix.map(|prefix| {
            text(format!("{prefix}  /"))
                .font(FONT)
                .color(p.text_faint)
                .truncate_fade()
        }))
        .child(
            text(title.to_owned())
                .font(FONT)
                .color(p.text_muted)
                .shrink()
                .truncate_fade(),
        )
        .child(icon(&icons::CHEVRON_DOWN, 16.).color(p.icon_muted))
}
fn stop(s: &mut Workspace) {
    if s.running()
        && let Some(run) = &s.run
    {
        s.request(code_one_protocol::tasks::Command::CancelRun { id: run.id.clone() });
    }
}
pub(super) fn view(s: &Workspace, cx: &mut Cx<Workspace>) -> El {
    let k = kit();
    let p = &k.c;
    let running = s.running();
    let field = text_input(history::field(s), FONT)
        .spans(spans(s))
        .key("composer")
        .label("Task prompt")
        .placeholder(
            if !s.starting() {
                "Add follow-up, / for commands, @ for context…"
            } else {
                "Ask anything, / for commands, @ for context…"
            },
            p.text_faint,
        )
        .w_full()
        .min_h(44.)
        .pl(16.)
        .pr(12.)
        .pt(16.)
        .pb(8.)
        .dir(rune::Direction::Auto)
        .dir_by_paragraph()
        .color(p.text_base)
        .on_edit(history::field_mut)
        .on_input_change(|s: &mut Workspace, _| {
            history::accept(s);
            s.composer_options = Suggestions::default();
        })
        .on_input_key(key)
        .on_submit(|s: &mut Workspace, tx| {
            if s.running() && s.composer.text.trim().is_empty() {
                if !tx.key_repeat() {
                    stop(s)
                }
            } else {
                s.create()
            }
        });
    let form = col()
        .key("prompt-form")
        .role("form")
        .w_full()
        .max_w(720.)
        .radius(10.)
        .fill(if k.dark { p.layer_01 } else { p.bg_base })
        .child(rune::auto_grow(field, 1, 9));
    let mut form = k.elevate(form, &k.elevation.raised);
    if s.saved_alternative.is_some() {
        form = form
            .child(
                text("Another client saved a different draft.")
                    .role("alert")
                    .color(p.text_base),
            )
            .child(
                row()
                    .gap(6.)
                    .child(
                        button("Use my draft", "draft-keep-local")
                            .on_press(|s: &mut Workspace| s.resolve_draft(true)),
                    )
                    .child(
                        button("Use saved draft", "draft-keep-saved")
                            .on_press(|s: &mut Workspace| s.resolve_draft(false)),
                    ),
            );
    }
    let enabled = running
        || (s.connected
            && (!s.busy || s.starting())
            && s.saved_alternative.is_none()
            && !history::field(s).text.trim().is_empty());
    let (action, label, glyph) = if running {
        ("stop-run", "Stop", &icons::STOP)
    } else {
        ("send", "Send", &icons::ARROW_UP)
    };
    let submit = el()
        .key(action)
        .role("button")
        .label(label)
        .help(label)
        .size(28., 28.)
        .radius(6.)
        .center()
        .fill(p.bg_icon_button_contrast)
        .gradient(p.submit_highlight, p.submit_highlight.alpha(0.))
        .child(icon(glyph, 16.).color(p.submit_icon));
    let submit = k
        .elevate(submit, &k.elevation.button_contrast)
        .focusable(enabled)
        .disabled(!enabled)
        .opacity(if enabled { 1. } else { 0.4 })
        .on_press(move |s: &mut Workspace| if running { stop(s) } else { s.create() });
    let toolbar = row()
        .h(44.)
        .w_full()
        .px(8.)
        .gap(2.)
        .center_y()
        .child(
            el().key("attach-file")
                .role("button")
                .label("Add text file")
                .help("Add a text file")
                .size(28., 28.)
                .mr(2.)
                .center()
                .focusable(true)
                .radius(6.)
                .hover(p.hover)
                .press(p.pressed)
                .on_press_tx(context::pick)
                .child(icon(&icons::PLUS, 16.).color(p.icon_muted)),
        )
        .child(s.permissions.mode_view(cx))
        .child(s.providers.chat_picker())
        .child(el().grow(1.))
        .child(submit);
    form = form.child(s.permissions.review_view(cx)).child(toolbar);
    if let Some(menu) = history::menu(s) {
        return form.child(menu);
    }
    if let Some((_, options)) = choices(s) {
        let active = s.composer_options.index.min(options.len() - 1);
        let mut list = menu("prompt-form", 280.)
            .role("listbox")
            .label("Suggestions")
            .max_h(250.)
            .scroll(ScrollSpec::default());
        for (i, choice) in options.into_iter().enumerate() {
            let mut item = option(&choice, &format!("suggest-{choice}"))
                .role("option")
                .preserve_focus_on_press(true);
            if i == active {
                item = item.fill(p.hover);
            }
            list =
                list.child(item.on_press_tx(move |s: &mut Workspace, tx| choose(s, &choice, tx)));
        }
        if s.file_mentions.limited
            && s.composer.text.get(..s.composer.focus).is_some_and(|t| {
                t.rsplit(char::is_whitespace)
                    .next()
                    .is_some_and(|w| w.starts_with('@'))
            })
        {
            list = list.child(
                text("Refine your file search for more matches.")
                    .font(FONT)
                    .color(p.text_faint),
            );
        }
        form = form.child(list);
    }
    form
}

pub(super) fn location(s: &Workspace) -> El {
    let p = &kit().c;
    let selected = s.projects.selected();
    let project = s
        .current
        .as_ref()
        .map_or(selected.as_deref(), |c| c.task.project.as_deref());
    let mut location = row()
        .key("prompt-location")
        .h(40.)
        .w_full()
        .max_w(720.)
        .px(8.)
        .gap(6.)
        .center_y()
        .child(s.projects.selector(project))
        .child(
            el().key("start-in-folder")
                .role("button")
                .label("Start in folder")
                .help("Start in folder")
                .size(28., 28.)
                .focusable(true)
                .center()
                .radius(6.)
                .hover(p.hover)
                .press(p.pressed)
                .child(icon(&icons::FOLDER, 16.).color(p.icon_muted))
                .on_press(|s: &mut Workspace| {
                    s.projects_request(serde_json::json!({"action":"projects.start_in_folder"}))
                }),
        );
    if let Some(path) = s.projects.primary_path(project) {
        location = location.child(
            text(path.to_owned())
                .font(FONT)
                .color(p.text_faint)
                .shrink()
                .truncate_fade()
                .help(path.to_owned()),
        );
    }
    location
}
