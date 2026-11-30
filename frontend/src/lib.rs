mod composer;
mod editor;
mod management;
#[cfg(not(target_arch = "wasm32"))]
mod native;
mod permissions;
mod projects;
mod providers;
mod settings;
mod shell;
mod terminal;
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
    #[cfg(not(target_arch = "wasm32"))]
    PreviewError(String),
    Connected(Result<(), String>),
    Reply(Box<Command>, Result<Reply, String>, bool),
}
#[derive(Default)]
pub struct Workspace {
    status: String,
    sender: Option<Sender<Event>>,
    inbox: Option<Receiver<Event>>,
    wake: Option<Waker>,
    tasks: Vec<Task>,
    inbox_offset: usize,
    archived: Vec<Task>,
    settings: Option<settings::Page>,
    providers: providers::Providers,
    permissions: permissions::Permissions,
    run: Option<code_one_protocol::tasks::Run>,
    now: f64,
    next_run_check: f64,
    watching: Option<(String, i64)>,
    management: management::Management,
    confirm_delete: Option<Option<String>>,
    current: Option<Conversation>,
    composer: TextEdit,
    editor_layout: bool,
    editor: editor::Editor,
    terminal: terminal::Terminal,
    terminal_panel: bool,
    projects: projects::Projects,
    skill_names: Vec<String>,
    activity: Option<(String, String)>,
    unread: Vec<Task>,
    next_home: f64,
    agent_panel: bool,
    panel_width: f32,
    resize_start: f32,
    queue: VecDeque<Command>,
    busy: bool,
    connected: bool,
    navigation: Option<Option<String>>,
}
impl Workspace {
    fn permissions_request(&mut self, request: serde_json::Value) {
        self.request(Command::Permissions { request });
    }
    fn providers_request(&mut self, request: serde_json::Value) {
        self.send_command(Command::Providers { request }, false);
    }
    fn running(&self) -> bool {
        self.run.as_ref().is_some_and(|r| {
            matches!(r.state.as_str(), "running" | "awaiting_approval")
                && self.current.as_ref().is_some_and(|c| c.task.id == r.task)
        })
    }
    fn start_run(&mut self, task: String, message: Option<String>) {
        let Some((provider, model)) = self.providers.selection() else {
            self.status = "Choose a connected model to send this task.".into();
            return;
        };
        let request = code_one_protocol::tasks::RunRequest {
            id: uuid::Uuid::new_v4().to_string(),
            task,
            message,
            provider: Some(provider.into()),
            model: Some(model.into()),
            host: self.providers.selection_host().map(String::from),
        };
        self.request(Command::StartRun { request });
    }
    fn terminal_request(&mut self, action: serde_json::Value) {
        self.editor_request(serde_json::json!({"op":"terminal","action":action}));
    }
    fn editor_request(&mut self, request: serde_json::Value) {
        self.send_command(Command::Editor { request }, false);
    }
    fn projects_request(&mut self, request: serde_json::Value) {
        self.send_command(Command::Projects { request }, false);
    }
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
        let Some(cmd) = self.queue.pop_front() else {
            return;
        };
        self.busy = true;
        self.send_command(cmd, true);
    }
    fn send_command(&self, cmd: Command, serial: bool) {
        let (Some(tx), Some(wake)) = (self.sender.clone(), self.wake.clone()) else {
            return;
        };
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::spawn(move || {
            let reply = native::command(&cmd).map_err(|e| e.to_string());
            let _ = tx.send(Event::Reply(Box::new(cmd), reply, serial));
            wake();
        });
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(async move {
            let reply = web::command(&cmd).await;
            let _ = tx.send(Event::Reply(Box::new(cmd), reply, serial));
            wake();
        });
    }
    fn create(&mut self) {
        if composer::execute(self) {
            return;
        }
        if !self.connected || self.busy || self.composer.text.trim().is_empty() || self.running() {
            return;
        }
        if self.providers.selection().is_none() {
            self.status = "Select a connected model to send this task.".into();
            return;
        }
        self.status.clear();
        if let Some(task) = &self.current {
            self.start_run(task.task.id.clone(), Some(self.composer.text.clone()));
            return;
        }
        self.request(Command::Create {
            mode: Some(self.permissions.draft_mode().into()),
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
            pane: Some(code_one_protocol::tasks::Pane {
                open: self.agent_panel,
                width: if self.panel_width > 0. {
                    self.panel_width as u16
                } else {
                    350
                },
            }),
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
                self.permissions.new_task();
                self.current = None;
                self.composer.clear();
                self.remember();
            }
        }
    }
    fn handle(&mut self, msg: Event) {
        match msg {
            #[cfg(not(target_arch = "wasm32"))]
            Event::PreviewError(msg) => self.status = msg,
            Event::Connected(Ok(())) => {
                self.connected = true;
                self.status.clear();
                self.next_home = self.now + 12.;
                self.request(Command::Bootstrap);
                let request = self.providers.refresh();
                self.providers_request(request);
            }
            Event::Connected(Err(e)) => self.status = e,
            Event::Reply(cmd, reply, serial) => {
                if let Command::WatchRun { id, revision } = cmd.as_ref()
                    && self
                        .watching
                        .as_ref()
                        .is_some_and(|(key, n)| key == id && n == revision)
                {
                    self.watching = None;
                }
                if serial {
                    self.busy = false;
                }
                match reply {
                    Ok(Reply::Bootstrap(replies)) => {
                        for (request, reply) in code_one_protocol::tasks::bootstrap_requests()
                            .into_iter()
                            .zip(replies)
                        {
                            self.handle(Event::Reply(Box::new(request), Ok(reply), false));
                        }
                    }
                    Ok(Reply::Management(value)) => {
                        self.management.receive(value);
                        self.request(Command::Home);
                    }
                    Ok(Reply::Permissions(value)) => {
                        let changed = matches!(cmd.as_ref(),Command::Permissions{request} if matches!(request["action"].as_str(),Some("tools.approve"|"tools.refuse"|"tools.set_mode"|"tools.arm")));
                        self.permissions.receive(value);
                        if changed && let Some(c) = &self.current {
                            self.request(Command::Open {
                                id: c.task.id.clone(),
                            });
                        }
                    }
                    Ok(Reply::Activity { id, text }) => self.activity = Some((id, text)),
                    Ok(Reply::Projects(value)) => {
                        let changed = value["action"] == "projects.select"
                            && value["selected"].as_str() != self.projects.selected().as_deref();
                        self.projects.receive(value);
                        if changed {
                            self.inbox_offset = 0;
                            self.navigate(None);
                        }
                    }
                    Ok(Reply::Home { skills, unread }) => {
                        self.skill_names = skills;
                        self.unread = unread;
                    }
                    Ok(Reply::Editor(value)) if value["domain"] == "terminal" => {
                        self.terminal.receive(value)
                    }
                    Ok(Reply::Editor(value)) => self.editor.receive(value),
                    Ok(Reply::Providers(value)) => self.providers.receive(value),
                    Ok(Reply::Run(run)) => {
                        let obsolete_watch = matches!(cmd.as_ref(),Command::WatchRun{id,..} if self.run.as_ref().is_none_or(|active|active.id!=*id));
                        if !obsolete_watch
                            && self.current.as_ref().is_some_and(|c| c.task.id == run.task)
                            && !self
                                .run
                                .as_ref()
                                .is_some_and(|r| r.id == run.id && r.revision > run.revision)
                        {
                            if let Command::StartRun { request } = cmd.as_ref()
                                && let Some(sent) = &request.message
                                && self.composer.text == *sent
                            {
                                self.composer.clear();
                                if let Some(c) = self.current.as_mut() {
                                    c.draft.clear();
                                    c.messages.push(code_one_protocol::tasks::Message {
                                        role: "user".into(),
                                        text: sent.clone(),
                                    });
                                }
                            }
                            if (run.state == "awaiting_approval"
                                || self.run.as_ref().is_some_and(|r| {
                                    r.id == run.id && r.state == "awaiting_approval"
                                }))
                                && self
                                    .run
                                    .as_ref()
                                    .is_none_or(|r| r.id != run.id || r.state != run.state)
                            {
                                self.permissions_request(
                                    serde_json::json!({"action":"tools.list","task":run.task}),
                                );
                            }
                            let reload =
                                !matches!(run.state.as_str(), "running" | "awaiting_approval")
                                    && self.run.as_ref().is_some_and(|r| {
                                        r.id == run.id
                                            && matches!(
                                                r.state.as_str(),
                                                "running" | "awaiting_approval"
                                            )
                                    });
                            let task = run.task.clone();
                            self.run = Some(run);
                            self.next_run_check = self.now;
                            if reload {
                                self.request(Command::Open { id: task });
                            }
                        }
                    }
                    Ok(Reply::Tasks(list)) => {
                        if matches!(cmd.as_ref(), Command::List { archived: true }) {
                            self.archived = list;
                        } else {
                            self.tasks = list;
                        }
                    }
                    Ok(Reply::View {
                        selected,
                        editor,
                        pane,
                    }) => {
                        if let Some(pane) = pane {
                            self.agent_panel = pane.open;
                            self.panel_width = f32::from(pane.width);
                        }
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
                            self.inbox_offset = 0;
                        }
                        let same = self
                            .current
                            .as_ref()
                            .is_some_and(|c| c.task.id == conversation.task.id);
                        let created = matches!(cmd.as_ref(), Command::Create { .. });
                        if !same {
                            self.composer = TextEdit::new(&conversation.draft);
                            self.run = None;
                        }
                        let latest = conversation.latest_run.clone();
                        let task = conversation.task.id.clone();
                        self.current = Some(conversation);
                        if !same {
                            let q = self.permissions.open(&task);
                            self.permissions_request(q);
                        }
                        self.remember();
                        if created {
                            self.start_run(task, None);
                        } else if let Some(id) = latest
                            && self.run.as_ref().is_none_or(|r| r.id != id)
                        {
                            self.request(Command::ReadRun { id });
                        }
                    }
                    Ok(Reply::Saved) => {
                        match cmd.as_ref() {
                            Command::Archive { id } => {
                                if self.current.as_ref().is_some_and(|c| c.task.id == *id) {
                                    self.current = None;
                                    self.permissions.new_task();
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
                        if matches!(cmd.as_ref(), Command::WatchRun { .. }) {
                            self.next_run_check = self.now + 2.;
                        }
                        if let Command::Permissions { request } = cmd.as_ref() {
                            self.permissions.receive(
                                serde_json::json!({"task":request["task"],"error":e.clone()}),
                            );
                        }
                        if matches!(cmd.as_ref(), Command::Projects { .. }) {
                            self.projects.receive(serde_json::json!({"error":e}));
                        }
                        if let Command::Editor { request } = cmd.as_ref() {
                            let mut failure = if request["op"] == "terminal" {
                                request["action"].clone()
                            } else {
                                request.clone()
                            };
                            failure["error"] = serde_json::json!(e);
                            if request["op"] == "terminal" {
                                self.terminal.receive(failure);
                            } else {
                                self.editor.receive(failure);
                            }
                        }
                        if matches!(cmd.as_ref(), Command::Providers { .. }) {
                            self.providers.failed();
                        }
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
    s.editor.set_waker(wake.clone());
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

fn poll(s: &mut Workspace, now: f64, tx: &mut Tx) -> bool {
    s.now = now;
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
    if s.connected && !s.busy && s.current.is_none() && s.now >= s.next_home {
        s.next_home = s.now + 12.;
        s.request(Command::Home);
    }
    if s.current.is_none() {
        tx.wake_after(Duration::from_secs(12));
    }
    if s.connected
        && let Some(request) = s.editor.tick(tx)
    {
        s.editor_request(request);
    }
    if s.connected
        && s.terminal_panel
        && s.editor_layout
        && s.settings.is_none()
        && let Some(request) = s.terminal.tick(tx)
    {
        s.terminal_request(request);
    }
    if let Some(request) = s.providers.monitor_if_due() {
        s.providers_request(request);
    }
    tx.wake_after(Duration::from_secs(60));
    if s.running()
        && let Some(run) = &s.run
    {
        let key = (run.id.clone(), run.revision);
        if s.watching.as_ref() != Some(&key) {
            if now >= s.next_run_check {
                s.watching = Some(key.clone());
                s.send_command(
                    Command::WatchRun {
                        id: key.0,
                        revision: key.1,
                    },
                    false,
                );
            } else {
                tx.wake_after(Duration::from_secs(2));
            }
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

#[cfg(not(target_arch = "wasm32"))]
pub fn run_desktop() {
    fn defer(s: &mut Workspace, quit: bool) -> bool {
        let dirty = s.editor.defer_exit(quit);
        if dirty {
            s.settings = None;
            s.activity = None;
            s.editor_layout = true;
        }
        dirty
    }
    rune::App::new(app())
        .on_close_request(|s, _| {
            if defer(s, false) {
                rune::CloseResponse::Defer
            } else {
                rune::CloseResponse::Close
            }
        })
        .on_quit_request(|s, _| {
            if defer(s, true) {
                rune::QuitResponse::Defer
            } else {
                rune::QuitResponse::Quit
            }
        })
        .run();
}
