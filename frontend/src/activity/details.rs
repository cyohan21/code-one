use crate::appearance::kit;
use code_one_protocol::response_usage::RunDetails;
use rune::{El, TextStyle, col, text};

fn usd(ticks: u64) -> String {
    let units = ticks / 10_000_000_000;
    let fraction = format!("{:010}", ticks % 10_000_000_000);
    let digits = fraction.trim_end_matches('0');
    format!("${units}.{}", &fraction[..digits.len().max(2)])
}

pub(super) fn view(details: &RunDetails) -> El {
    let c = &kit().c;
    let receipt = details.response.as_ref();
    let count = |n: Option<u64>| n.map(|n| n.to_string()).unwrap_or_else(|| "Unknown".into());
    let provider = match details.provider.as_deref() {
        Some("codex") => "Codex",
        Some("openai-api") => "OpenAI API",
        Some("ollama") => "Ollama",
        Some("google") => "Google",
        Some("anthropic") => "Anthropic",
        Some("xai") => "xAI",
        _ => "Unknown",
    };
    let (model_label, model) = match receipt.and_then(|r| r.model.as_deref()) {
        Some(m) => ("Model", m),
        None => (
            "Selected model",
            details.selected_model.as_deref().unwrap_or("Unknown"),
        ),
    };
    let mut card = col()
        .w_full()
        .padding(10.)
        .gap(4.)
        .radius(7.)
        .fill(c.layer_01)
        .child(
            text("Latest run")
                .font(TextStyle::new(13., 600.))
                .color(c.text_base),
        );
    let mut fields = vec![format!("{provider} · {model_label}  {model}")];
    if let Some(state) = &details.state {
        fields.push(format!("Status  {}", state.replace('_', " ")));
    }
    if let Some(r) = receipt {
        fields.push(format!("Last response · {} tokens", count(r.total)));
        fields.push(format!(
            "Input  {}    Output  {}",
            count(r.input),
            count(r.output)
        ));
        if let Some(n) = r.cached_input {
            fields.push(format!("Cached input  {n}"));
        }
        if let Some(n) = r.reasoning {
            fields.push(format!("Reasoning output  {n}"));
        }
        fields.push(format!(
            "Response cost  {}",
            r.usd_ticks.map(usd).unwrap_or_else(|| "Unknown".into())
        ));
    } else {
        fields.push("Response usage and cost are unknown.".into());
    }
    if let Some(usage) = &details.session
        && usage.receipts > 0
    {
        fields.push(format!(
            "Session · {} recorded {}",
            usage.receipts,
            if usage.receipts == 1 {
                "response"
            } else {
                "responses"
            }
        ));
        if let Some(tokens) = usage.tokens {
            fields.push(format!(
                "Reported tokens  {}  ({} of {} responses)",
                tokens, usage.with_tokens, usage.receipts
            ));
        }
        if let Some(cost) = usage.usd_ticks {
            fields.push(format!(
                "Reported cost  {}  ({} of {} responses)",
                usd(cost),
                usage.with_cost,
                usage.receipts
            ));
        }
    }
    for field in fields {
        card = card.child(
            text(field)
                .font(TextStyle::new(12., 440.))
                .selectable(true)
                .wrap()
                .color(c.text_muted),
        );
    }
    card
}
