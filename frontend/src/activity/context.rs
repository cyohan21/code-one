use crate::{Workspace, appearance::kit, shell::meter_ring};
use code_one_protocol::response_usage::{ContextLimit, ResponseUsage};
use rune::{El, TextStyle, row, text};

pub(super) struct Context {
    pub limit: Option<ContextLimit>,
    pub used: Option<u64>,
}

impl Context {
    pub fn new(receipt: Option<&ResponseUsage>, selected: Option<ContextLimit>) -> Self {
        // A receipt belongs to the model that answered, even after a change in the picker.
        let limit = match receipt {
            Some(r) => r.context,
            None => selected,
        }
        .filter(|v| v.tokens() > 0);
        let used = receipt.and_then(|r| match limit {
            Some(ContextLimit::Input(_)) => r.input,
            _ => r.total,
        });
        Self { limit, used }
    }
    pub fn fraction(&self) -> Option<f64> {
        Some(self.used? as f64 / self.limit?.tokens() as f64)
    }
    pub fn name(&self) -> &'static str {
        if matches!(self.limit, Some(ContextLimit::Input(_))) {
            "Input window"
        } else {
            "Context window"
        }
    }
    pub fn percent(&self) -> Option<String> {
        self.fraction().map(|f| {
            if f > 0. && f < 0.005 {
                "<1%".into()
            } else {
                format!("{:.0}%", f * 100.)
            }
        })
    }
}

pub(super) fn number(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.char_indices() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn short(n: u64) -> String {
    if n < 1000 {
        return n.to_string();
    }
    let (unit, suffix) = if n >= 1_000_000 {
        (1_000_000., "M")
    } else {
        (1000., "k")
    };
    format!(
        "{}{suffix}",
        format!("{:.1}", n as f64 / unit).trim_end_matches(".0")
    )
}

pub(super) fn measured(s: &Workspace) -> Option<&ResponseUsage> {
    let task = s.current.as_ref()?;
    task.previous_usage.as_ref().or(task.response.as_ref())
}
pub(crate) fn indicator(s: &Workspace) -> El {
    let c = &kit().c;
    let receipt = measured(s);
    let usage = Context::new(receipt, s.providers.selected_window());
    let limit = usage.limit.map(ContextLimit::tokens);
    let pct = usage.percent();
    let description = match (usage.used, limit) {
        (Some(n), Some(l)) => format!(
            "{} of {} tokens used ({})",
            number(n),
            number(l),
            pct.as_deref().unwrap_or_default()
        ),
        (None, Some(l)) => format!("{} tokens available; usage not reported", number(l)),
        (Some(n), None) => format!("{} tokens used; limit unavailable", number(n)),
        _ => "Limit and usage unavailable".into(),
    };
    let compact = s.narrow_window || s.editor_layout;
    let caption = if compact {
        pct.clone()
            .or_else(|| limit.or(usage.used).map(short))
            .unwrap_or_default()
    } else {
        match (usage.used, limit) {
            (Some(n), Some(l)) => format!("{} / {}", short(n), short(l)),
            (_, Some(n)) => format!("{} {}", usage.name(), short(n)),
            (Some(n), None) => format!("Context {}", short(n)),
            _ => "Context".into(),
        }
    };
    let model = receipt.and_then(|r| r.model.as_deref()).or_else(|| {
        if receipt.is_none() {
            s.providers.selection().map(|v| v.1)
        } else {
            None
        }
    });
    let mut hint = format!(
        "{}{} · {description}",
        usage.name(),
        model.map(|s| format!(" · {s}")).unwrap_or_default()
    );
    if receipt.is_some() {
        hint.push_str(" · Last measured response");
        if let Some(next) = s.providers.selected_window()
            && Some(next) != usage.limit
            && let Some((_, model)) = s.providers.selection()
        {
            hint.push_str(&format!(
                " · Selected model {model}: {} tokens ({})",
                number(next.tokens()),
                if matches!(next, ContextLimit::Input(_)) {
                    "input limit"
                } else {
                    "context window"
                }
            ));
        }
    }
    row()
        .key("composer-context")
        .role("button")
        .label(&hint)
        .help(&hint)
        .focusable(true)
        .h(28.)
        .px(4.)
        .gap(4.)
        .center_y()
        .radius(6.)
        .hover(c.hover)
        .child(meter_ring(
            usage.fraction().unwrap_or(0.) as f32,
            c.icon_accent,
        ))
        .children((!caption.is_empty()).then(|| {
            text(caption)
                .font(TextStyle::new(12., 500.))
                .color(c.text_muted)
        }))
        .on_press(super::open)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn context_uses_the_receipts_own_window_and_token_basis() {
        let mut r = ResponseUsage {
            input: Some(56),
            output: Some(10),
            cached_input: Some(20),
            reasoning: Some(3),
            total: Some(66),
            context: Some(ContextLimit::Window(256)),
            ..Default::default()
        };
        let next = Some(ContextLimit::Window(1000));
        let context = Context::new(Some(&r), next);
        assert_eq!(
            (context.used, context.percent().as_deref()),
            (Some(66), Some("26%"))
        );
        r.context = Some(ContextLimit::Input(100));
        assert_eq!(
            Context::new(Some(&r), next).percent().as_deref(),
            Some("56%")
        );
        r.context = None;
        assert!(Context::new(Some(&r), next).percent().is_none());
        assert_eq!(Context::new(None, next).limit, next);
        assert!(Context::new(None, next).used.is_none());
    }
}
