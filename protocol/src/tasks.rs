use serde::{Deserialize, Serialize};

pub const COMMAND: &str = "/api/command";

#[derive(Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Command {
    Management {
        request: serde_json::Value,
    },
    Editor {
        request: serde_json::Value,
    },
    Restore,
    Archive {
        id: String,
    },
    RestoreArchive {
        id: Option<String>,
    },
    DeleteArchived {
        id: Option<String>,
    },
    Remember {
        selected: Option<String>,
        editor: bool,
    },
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
    Management(serde_json::Value),
    Editor(serde_json::Value),
    View {
        selected: Option<String>,
        editor: bool,
    },
    Tasks(Vec<Task>),
    Conversation(Conversation),
    Saved,
}
