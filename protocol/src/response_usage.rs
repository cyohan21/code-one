//! Measurements for one completed provider response. Cached input is a subset of input.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextLimit {
    Window(u64),
    Input(u64),
}

impl ContextLimit {
    pub fn tokens(self) -> u64 {
        match self {
            Self::Window(n) | Self::Input(n) => n,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SessionStats {
    pub messages: u64,
    pub user: u64,
    pub assistant: u64,
    pub created: Option<String>,
    pub updated: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ResponseUsage {
    pub model: Option<String>,
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub cached_input: Option<u64>,
    /// Reasoning tokens are included in output when reported by the provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<ContextLimit>,
    pub total: Option<u64>,
    /// xAI supplies the actual charge in units of 10^-10 USD.
    pub usd_ticks: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunDetails {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    pub provider: Option<String>,
    pub selected_model: Option<String>,
    pub response: Option<ResponseUsage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionUsage>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SessionUsage {
    pub receipts: u64,
    pub tokens: Option<u64>,
    pub with_tokens: u64,
    pub usd_ticks: Option<u64>,
    pub with_cost: u64,
}
