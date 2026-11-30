use serde::{Deserialize, Serialize};

pub const VERSION: u16 = 1;
pub const HELLO: &str = "/api/hello";

#[derive(Serialize, Deserialize)]
pub struct Hello {
    pub version: u16,
    pub instance: String,
}
