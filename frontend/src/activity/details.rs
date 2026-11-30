use super::context::{Context, number};
use crate::{Workspace, appearance::kit, shell::meter_ring};
use code_one_protocol::response_usage::{RunDetails, SessionStats};
use rune::{El, TextStyle, col, el, row, text};

fn usd(ticks: u64) -> String {
    let units = ticks / 10_000_000_000;
    let fraction = format!("{:010}", ticks % 10_000_000_000);
    let digits = fraction.trim_end_matches('0');
    format!("${units}.{}", &fraction[..digits.len().max(2)])
}

fn count(n: Option<u64>) -> String {
    n.map(number).unwrap_or_else(|| "—".into())
}

fn cell(name: &str, value: String) -> El {
    let c = &kit().c;
    col()
        .w(0.)
        .grow(1.)
        .shrink()
        .min_w(0.)
        .gap(3.)
        .role("cell")
        .px(12.)
        .py(8.)
        .child(
            text(name)
                .font(TextStyle::new(12., 440.).lh(17.))
                .color(c.text_muted),
        )
        .child(
            text(value)
                .font(TextStyle::new(14., 540.).lh(19.))
                .color(c.text_base)
                .selectable(true)
                .wrap(),
        )
}

fn group(title: &str, fields: Vec<(&str, String)>, compact: bool) -> El {
    let c = &kit().c;
    let mut table = col()
        .role("table")
        .label(title)
        .w_full()
        .radius(8.)
        .fill(c.layer_01);
    let width = if compact { 1 } else { 2 };
    for (i, pair) in fields.chunks(width).enumerate() {
        let mut line = row().role("row").w_full();
        if i > 0 {
            line = line.border_sides([0., 0., 1., 0.], c.border_muted);
        }
        for (label, value) in pair {
            line = line.child(cell(label, value.clone()));
        }
        if pair.len() < width {
            line = line.child(el().grow(1.).px(12.));
        }
        table = table.child(line);
    }
    col()
        .w_full()
        .gap(6.)
        .child(
            text(title)
                .font(TextStyle::new(13., 600.))
                .color(c.text_base),
        )
        .child(table)
}

pub(super) fn view(
    s: &Workspace,
    details: Option<&RunDetails>,
    stats: Option<&SessionStats>,
) -> El {
    let c = &kit().c;
    let r = details.and_then(|d| d.response.as_ref());
    let selected = if details.is_none() {
        s.providers.selection()
    } else {
        None
    };
    let provider = details
        .and_then(|d| d.provider.as_deref())
        .or_else(|| selected.map(|v| v.0));
    let provider = match provider {
        Some("codex") => "Codex",
        Some("openai-api") => "OpenAI API",
        Some("google") => "Google",
        Some("anthropic") => "Anthropic",
        Some("xai") => "xAI",
        Some("ollama") => "Ollama",
        _ => "—",
    };
    let model = r
        .and_then(|r| r.model.as_deref())
        .or_else(|| details.and_then(|d| d.selected_model.as_deref()))
        .or_else(|| selected.map(|v| v.1))
        .unwrap_or("—");
    let compact = s.narrow_window || (s.editor_layout && s.panel_open() && s.panel_width < 560.);
    let measured = r
        .filter(|r| r.total.is_some() || r.input.is_some())
        .or_else(|| super::context::measured(s));
    let context = Context::new(measured, s.providers.selected_window());
    let mut report = col()
        .w_full()
        .gap(12.)
        .child(
            row()
                .w_full()
                .gap(8.)
                .center_y()
                .child(meter_ring(
                    context.fraction().unwrap_or(0.) as f32,
                    c.icon_accent,
                ))
                .child(
                    text(context.name())
                        .font(TextStyle::new(15., 580.))
                        .color(c.text_base),
                )
                .children(
                    context
                        .percent()
                        .map(|p| text(format!("{p} used")).color(c.text_muted)),
                ),
        )
        .child(group(
            "Latest response",
            vec![
                ("Provider", provider.into()),
                ("Model", model.into()),
                (context.name(), count(context.limit.map(|v| v.tokens()))),
                ("Tokens used in window", count(context.used)),
                ("Input tokens", count(r.and_then(|v| v.input))),
                ("Output tokens", count(r.and_then(|v| v.output))),
                ("Cached input", count(r.and_then(|v| v.cached_input))),
                ("Cache writes", count(r.and_then(|v| v.cache_write))),
                ("Reasoning output", count(r.and_then(|v| v.reasoning))),
                ("Total tokens", count(r.and_then(|v| v.total))),
                (
                    "Response cost",
                    r.and_then(|v| v.usd_ticks)
                        .map(usd)
                        .unwrap_or_else(|| "—".into()),
                ),
                (
                    "Run status",
                    details
                        .and_then(|d| d.state.as_deref())
                        .unwrap_or("—")
                        .replace('_', " "),
                ),
            ],
            compact,
        ));
    let u = details.and_then(|d| d.session.as_ref());
    let covered = |value: Option<String>, coverage: u64| match (value, u) {
        (Some(v), Some(u)) if coverage < u.receipts => {
            format!("{v} ({coverage}/{} responses)", u.receipts)
        }
        (Some(v), _) => v,
        _ => "—".into(),
    };
    report = report.child(group(
        "Session totals",
        vec![
            (
                "Reported tokens",
                covered(
                    u.and_then(|v| v.tokens).map(number),
                    u.map_or(0, |v| v.with_tokens),
                ),
            ),
            (
                "Reported cost",
                covered(
                    u.and_then(|v| v.usd_ticks).map(usd),
                    u.map_or(0, |v| v.with_cost),
                ),
            ),
            ("Recorded responses", count(u.map(|v| v.receipts))),
            ("Messages", count(stats.map(|v| v.messages))),
            ("User messages", count(stats.map(|v| v.user))),
            ("Assistant messages", count(stats.map(|v| v.assistant))),
            (
                "Created",
                stats
                    .and_then(|v| v.created.clone())
                    .unwrap_or_else(|| "—".into()),
            ),
            (
                "Last activity",
                stats
                    .and_then(|v| v.updated.clone())
                    .unwrap_or_else(|| "—".into()),
            ),
        ],
        compact,
    ));
    report
}
