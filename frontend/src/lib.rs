mod management;
#[cfg(not(target_arch = "wasm32"))]
mod native;
mod settings;
mod shell;
#[cfg(target_arch = "wasm32")]
mod web;

use code_one_protocol::tasks::{Command, Conversation, Reply, Task};
use rune::{AppSpec, TextEdit, Tx, Waker};
use std::{
    collections::VecDeque,
    sync::mpsc::{self, Receiver, Sender},
    time::Duration,
};

enum Event {
    Connected(Result<(), String>),
    Reply(Box<Command>, Result<Reply, String>),
}
#[derive(Default)]
pub struct Workspace {
    status: String,
    sender: Option<Sender<Event>>,
    inbox: Option<Receiver<Event>>,
    wake: Option<Waker>,
    tasks: Vec<Task>,
    archived: Vec<Task>,
    settings: Option<settings::Page>,
    management: management::Management,
    confirm_delete: Option<Option<String>>,
    current: Option<Conversation>,
    composer: TextEdit,
    editor_layout: bool,
    queue: VecDeque<Command>,
    busy: bool,
    connected: bool,
    navigation: Option<Option<String>>,
}
impl Workspace {
    fn management_request(&mut self, request: serde_json::Value) {
        self.request(Command::Management { request });
    }
    fn request(&mut self, cmd: Command) {
        self.queue.push_back(cmd);
        self.dispatch();
    }
    fn dispatch(&mut self) {
        if self.busy || !self.connected {
            return;
        }
        let (Some(tx), Some(wake)) = (self.sender.clone(), self.wake.clone()) else {
            return;
        };
        let Some(cmd) = self.queue.pop_front() else {
            return;
        };
        self.busy = true;
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::spawn(move || {
            let reply = native::command(&cmd).map_err(|e| e.to_string());
            let _ = tx.send(Event::Reply(Box::new(cmd), reply));
            wake();
        });
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(async move {
            let reply = web::command(&cmd).await;
            let _ = tx.send(Event::Reply(Box::new(cmd), reply));
            wake();
        });
    }
    fn create(&mut self) {
        if !self.connected
            || self.busy
            || self.composer.text.trim().is_empty()
            || self.current.is_some()
        {
            return;
        }
        self.request(Command::Create {
            id: uuid::Uuid::new_v4().to_string(),
            prompt: self.composer.text.clone(),
        });
    }
    fn save_draft(&mut self) {
        let Some(task) = self.current.as_ref() else {
            return;
        };
        if self.busy || task.draft == self.composer.text {
            return;
        }
        self.request(Command::Draft {
            id: task.task.id.clone(),
            previous: task.draft.clone(),
            text: self.composer.text.clone(),
        });
    }
    fn remember(&mut self) {
        self.request(Command::Remember {
            selected: self.current.as_ref().map(|c| c.task.id.clone()),
            editor: self.editor_layout,
        });
    }
    fn navigate(&mut self, target: Option<String>) {
        self.navigation = Some(target);
        self.finish_navigation();
    }
    fn finish_navigation(&mut self) {
        if self.busy || self.navigation.is_none() {
            return;
        }
        if self
            .current
            .as_ref()
            .is_some_and(|task| task.draft != self.composer.text)
        {
            self.save_draft();
            return;
        }
        match self.navigation.take().flatten() {
            Some(id) => self.request(Command::Open { id }),
            None => {
                self.current = None;
                self.composer.clear();
                self.remember();
            }
        }
    }
    fn handle(&mut self, msg: Event) {
        match msg {
            Event::Connected(Ok(())) => {
                self.connected = true;
                self.status.clear();
                self.request(Command::List { archived: false });
                self.request(Command::Restore);
            }
            Event::Connected(Err(e)) => self.status = e,
            Event::Reply(cmd, reply) => {
                self.busy = false;
                match reply {
                    Ok(Reply::Management(value)) => self.management.receive(value),
                    Ok(Reply::Editor(_)) => {}
                    Ok(Reply::Tasks(list)) => {
                        if matches!(cmd.as_ref(), Command::List { archived: true }) {
                            self.archived = list;
                        } else {
                            self.tasks = list;
                        }
                    }
                    Ok(Reply::View { selected, editor }) => {
                        self.editor_layout = editor;
                        if let Some(id) = selected {
                            self.request(Command::Open { id });
                        }
                    }
                    Ok(Reply::Conversation(conversation)) => {
                        if matches!(cmd.as_ref(), Command::Create { .. })
                            && !self.tasks.iter().any(|t| t.id == conversation.task.id)
                        {
                            self.tasks.insert(0, conversation.task.clone());
                        }
                        self.composer = TextEdit::new(&conversation.draft);
                        self.current = Some(conversation);
                        self.remember();
                    }
                    Ok(Reply::Saved) => {
                        match cmd.as_ref() {
                            Command::Archive { id } => {
                                if self.current.as_ref().is_some_and(|c| c.task.id == *id) {
                                    self.current = None;
                                    self.composer.clear();
                                }
                                self.request(Command::List { archived: false });
                            }
                            Command::RestoreArchive { .. } | Command::DeleteArchived { .. } => {
                                self.confirm_delete = None;
                                self.request(Command::List { archived: true });
                                self.request(Command::List { archived: false });
                            }
                            _ => {}
                        }
                        if let Command::Draft { id, text, .. } = *cmd
                            && let Some(task) = self.current.as_mut()
                            && task.task.id == id
                        {
                            task.draft = text;
                        }
                    }
                    Err(e) => {
                        if matches!(cmd.as_ref(), Command::Management { .. }) {
                            self.management.receive(serde_json::json!({"error":e}));
                        }
                        self.status = e;
                        self.navigation = None;
                    }
                }
                self.dispatch();
                self.finish_navigation();
            }
        }
    }
}

fn setup(s: &mut Workspace, wake: Waker) {
    let (tx, rx) = mpsc::channel();
    s.inbox = Some(rx);
    s.sender = Some(tx.clone());
    s.wake = Some(wake.clone());
    s.status = "Connecting…".into();
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::spawn(move || {
        let result = native::connect().map(|_| ()).map_err(|e| e.to_string());
        let _ = tx.send(Event::Connected(result));
        wake();
    });
    #[cfg(target_arch = "wasm32")]
    wasm_bindgen_futures::spawn_local(async move {
        let _ = tx.send(Event::Connected(web::connect().await));
        wake();
    });
}

fn poll(s: &mut Workspace, _: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    while let Some(event) = s.inbox.as_ref().and_then(|rx| rx.try_recv().ok()) {
        s.handle(event);
        changed = true;
    }
    if s.current
        .as_ref()
        .is_some_and(|task| task.draft != s.composer.text)
        && s.status.is_empty()
    {
        s.save_draft();
        if s.busy {
            tx.wake_after(Duration::from_millis(250));
        }
    }
    changed
}

pub fn app() -> AppSpec<Workspace> {
    AppSpec {
        setup: Some(setup),
        poll: Some(poll),
        ..AppSpec::new("Code: One", (1120., 760.), Workspace::default, shell::view)
    }
}
