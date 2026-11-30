//! A cursor addresses one occurrence in a stored message's visible text.
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Cursor {
    pub sequence: i64,
    pub offset: usize,
}
#[derive(Serialize, Deserialize)]
pub struct Match {
    pub at: Cursor,
    pub before: String,
    pub found: String,
    pub after: String,
    pub wrapped: bool,
}

#[derive(Serialize, Deserialize)]
pub struct Page {
    pub older: Option<i64>,
    pub newer: Option<i64>,
    pub messages: Vec<crate::tasks::Message>,
}
