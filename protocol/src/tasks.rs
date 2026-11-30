use serde::{Deserialize, Serialize};

pub const COMMAND: &str = "/api/command";

#[derive(Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Command {
    List {
        archived: bool,
    },
    Create {
        id: String,
        prompt: String,
    },
    Open {
        id: String,
    },
    Draft {
        id: String,
        previous: String,
        text: String,
    },
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub title: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Message {
    pub role: String,
    pub text: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Conversation {
    pub task: Task,
    pub draft: String,
    pub messages: Vec<Message>,
}
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Reply {
    Tasks(Vec<Task>),
    Conversation(Conversation),
    Saved,
}
