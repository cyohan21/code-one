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
    Home,
    Providers {
        request: serde_json::Value,
    },
    Projects {
        request: serde_json::Value,
    },
    StartRun {
        id: String,
        task: String,
        message: Option<String>,
        model: Option<String>,
    },
    ReadRun {
        id: String,
    },
    CancelRun {
        id: String,
    },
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
pub struct Run {
    pub id: String,
    pub task: String,
    pub state: String,
    pub text: String,
    pub error: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Conversation {
    pub project: Option<String>,
    pub latest_run: Option<String>,
    pub task: Task,
    pub draft: String,
    pub messages: Vec<Message>,
}
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Reply {
    Home {
        skills: Vec<String>,
        unread: Vec<Task>,
    },
    Run(Run),
    Providers(serde_json::Value),
    Projects(serde_json::Value),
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
