use crate::Workspace;
use rune::{Cx, El, ScrollSpec, col, el, row, text, tok};
use serde_json::{Value, json};

#[derive(Default)]
pub struct Providers {
    generation: u64,
    state: Value,
    loading: bool,
    failed: bool,
}

fn now() -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        (web_sys::js_sys::Date::now() / 1000.) as u64
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |t| t.as_secs())
    }
}

impl Providers {
    pub fn refresh(&mut self) -> Value {
        self.generation = self.generation.wrapping_add(1);
        self.state = Value::Null;
        self.loading = true;
        self.failed = false;
        json!({"action":"refresh","generation":self.generation})
    }
    pub fn receive(&mut self, value: Value) {
        if value["generation"].as_u64() != Some(self.generation) || value["action"] != "refresh" {
            return;
        }
        self.loading = false;
        self.failed = false;
        self.state = value;
    }
    pub fn failed(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.state = Value::Null;
        self.loading = false;
        self.failed = true;
    }
    fn fresh(&self) -> bool {
        self.state["checkedAt"]
            .as_u64()
            .is_some_and(|t| now().abs_diff(t) < 300)
    }
    /// Most constrained current bucket for the settings indicator, including genuine zero.
    pub fn remaining(&self) -> Option<u8> {
        if !self.fresh() {
            return None;
        }
        self.state["windows"]
            .as_array()?
            .iter()
            .filter(|w| w["resetsAt"].as_u64().is_none_or(|t| t > now()))
            .filter_map(|w| w["remaining"].as_u64().filter(|v| *v <= 100))
            .min()
            .map(|v| v as u8)
    }
    pub fn view(&self, _: &mut Cx<Workspace>) -> El {
        let p = tok::theme(true);
        let refresh = button("Refresh", "refresh-usage")
            .disabled(self.loading)
            .on_press(|s: &mut Workspace| {
                let request = s.providers.refresh();
                s.providers_request(request);
            });
        let mut body = col().w_full().gap(14.).child(
            row()
                .w_full()
                .center_y()
                .child(text("Usage").font(tok::type_::TITLE).color(p.text).grow(1.))
                .child(refresh),
        );
        body = body.child(label("Local Codex account"));
        if self.loading {
            body = body.child(label("Checking your plan and limits…"));
        } else if self.failed {
            body = body.child(label("Could not reach the provider service."));
        } else if let Some(reason) = self.state["error"].as_str() {
            body = body.child(label(reason));
        } else if self.state["connected"] != true {
            body = body.child(label("Refresh to check the Codex login on this computer."));
        } else if !self.fresh() {
            body = body.child(label("Usage has expired. Refresh to check your limits."));
        } else {
            let plan = self.state["plan"].as_str().unwrap_or("Plan unavailable");
            body = body
                .child(heading(&format!("ChatGPT · {plan}")))
                .child(heading("Plan limits"));
            let windows = self.state["windows"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            if windows.is_empty() {
                body = body.child(label("Codex did not report any plan limits."));
            }
            for window in windows {
                body = body.child(limit(window));
            }
            if let Some(count) = self.state["availableResets"].as_u64() {
                body = body.child(label(&format!("Available usage resets · {count}")));
            }
        }
        body = body.child(
            button("View usage on ChatGPT", "provider-dashboard").on_press(|s: &mut Workspace| {
                #[cfg(target_arch = "wasm32")]
                {
                    if let Some(window) = web_sys::window() {
                        let _ = window.open_with_url_and_target_and_features(
                            "https://chatgpt.com/codex/settings/usage",
                            "_blank",
                            "noopener,noreferrer",
                        );
                    }
                    let _ = s;
                }
                #[cfg(not(target_arch = "wasm32"))]
                s.providers_request(
                    json!({"action":"open_usage","generation":s.providers.generation}),
                );
            }),
        );
        body = body.child(heading("Providers"));
        let model_count = self.state["models"].as_array().map_or(0, Vec::len);
        let status = if self.state["connected"] == true && self.fresh() {
            format!("Connected · {model_count} models")
        } else {
            "Connection unverified".into()
        };
        body = body.child(provider_row("OpenAI / Codex", &status));
        for name in ["Claude", "Gemini", "Grok", "Ollama"] {
            body = body.child(provider_row(name, "Unavailable"));
        }
        col()
            .w_full()
            .h_full()
            .padding(24.)
            .fill(p.bg)
            .scroll(ScrollSpec::default())
            .child(body)
    }
}
fn label(value: &str) -> El {
    text(value.to_owned())
        .font(tok::type_::LABEL)
        .color(tok::theme(true).text_secondary)
}
fn heading(value: &str) -> El {
    text(value.to_owned())
        .font(tok::type_::TITLE)
        .color(tok::theme(true).text)
}
fn button(title: &str, key: &str) -> El {
    el().key(key)
        .role("button")
        .label(title)
        .focusable(true)
        .w_fit()
        .h(32.)
        .px(12.)
        .center()
        .radius(6.)
        .fill(tok::theme(true).control_off)
        .child(heading(title))
}
fn provider_row(name: &str, status: &str) -> El {
    row()
        .w_full()
        .center_y()
        .child(heading(name).grow(1.))
        .child(label(status))
}
fn limit(window: &Value) -> El {
    let p = tok::theme(true);
    let name = match window["minutes"].as_u64() {
        Some(10080) => "Weekly limit".into(),
        Some(300) => "5-hour limit".into(),
        Some(n) if n % 60 == 0 => format!("{}-hour limit", n / 60),
        Some(n) => format!("{n}-minute limit"),
        None => "Usage limit".into(),
    };
    let bucket = window["bucket"].as_str().unwrap_or("Codex");
    let reset = window["resetsAt"]
        .as_u64()
        .map(|at| {
            if at <= now() {
                return "Reset time reached · refresh usage".into();
            }
            let minutes = (at - now()).div_ceil(60);
            format!("Resets in {}h {}m", minutes / 60, minutes % 60)
        })
        .unwrap_or_else(|| "Reset time unavailable".into());
    let current = window["resetsAt"].as_u64().is_none_or(|t| t > now());
    let value = window["remaining"]
        .as_u64()
        .filter(|v| *v <= 100 && current);
    let mut card = col()
        .w_full()
        .radius(8.)
        .padding(12.)
        .gap(6.)
        .fill(p.card)
        .child(
            row()
                .w_full()
                .child(heading(&name).grow(1.))
                .child(label(bucket)),
        )
        .child(label(&reset));
    if let Some(n) = value {
        let color = if n <= 10 {
            rune::oklch(0.67, 0.21, 27.)
        } else {
            rune::oklch(0.77, 0.14, 157.)
        };
        let mut track = row().w_full().h(5.).radius(2.).fill(p.control_off);
        if n > 0 {
            track = track.child(el().grow(n as f32).h(5.).radius(2.).fill(color));
        }
        if n < 100 {
            track = track.child(el().grow((100 - n) as f32).h(5.));
        }
        card = card.child(label(&format!("{n}% left"))).child(track);
    }
    card
}
