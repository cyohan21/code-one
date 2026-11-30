use crate::{Workspace, appearance::kit, shell};
use code_one_protocol::tasks::Command;
use rune::{El, PointerPress, el};
use rune_kit::{MenuItem, context_menu};

#[derive(Default)]
pub(super) struct NewDrafts {
    /// The initial write keeps this identity across retries and file-picking callbacks.
    identity: Option<(String, Option<String>)>,
    menu: Option<(String, PointerPress)>,
    send_after_save: Option<(String, String)>,
}
impl Workspace {
    pub(super) fn starting(&self) -> bool {
        self.current.as_ref().is_none_or(|t| t.task.parked)
    }
    pub(super) fn draft_dirty(&self) -> bool {
        self.current
            .as_ref()
            .map_or(!self.wire().is_empty(), |c| c.draft != self.wire())
    }
    pub(super) fn compose_id(&mut self) -> String {
        if let Some(c) = &self.current {
            return c.task.id.clone();
        }
        self.new_drafts
            .identity
            .get_or_insert_with(|| (uuid::Uuid::new_v4().to_string(), self.projects.selected()))
            .0
            .clone()
    }
    pub(super) fn defer_new_send(&mut self) {
        let id = self.compose_id();
        self.new_drafts.send_after_save = Some((id, self.wire().into_owned()));
    }
    pub(super) fn cancel_new_send(&mut self) {
        self.new_drafts.send_after_save = None;
    }
    pub(super) fn finish_new_send(&mut self) {
        if self.busy {
            return;
        }
        if let Some((id, text)) = self.new_drafts.send_after_save.take()
            && self.starting()
            && self.settings.is_none()
            && self.navigation.is_none()
            && self.wire() == text
            && self.compose_id() == id
        {
            self.create();
        }
    }
    pub(super) fn reset_new_id(&mut self) {
        self.new_drafts.identity = None;
        self.location.forget_choice();
    }
    pub(super) fn park(&mut self) {
        if self.busy || !self.connected || self.wire().is_empty() || self.current.is_some() {
            return;
        }
        let id = self.compose_id();
        let project = self
            .new_drafts
            .identity
            .as_ref()
            .and_then(|(_, p)| p.clone());
        self.request(Command::Park {
            folder: self.location.choice.clone(),
            id,
            project,
            text: self.wire().into_owned(),
            mode: self.permissions.draft_mode().into(),
        });
    }
}

pub(super) fn cards(s: &Workspace, mut items: El) -> El {
    let project = s.projects.selected();
    let mut drafts = s
        .tasks
        .iter()
        .filter(|t| t.parked && (project.is_none() || t.project == project))
        .peekable();
    if drafts.peek().is_none() && s.current.is_some() {
        return items;
    }
    items = items.child(shell::section("Drafts"));
    if s.current.is_none() {
        let name = s.projects.selected_name().unwrap_or("Personal");
        items = items.child(
            shell::inbox_card("New session", name, "current-draft", true, None)
                .on_press(|s: &mut Workspace| s.inbox_drawer = false),
        );
    }
    for draft in drafts {
        let id = draft.id.clone();
        let target = id.clone();
        let preview;
        let title = if s.current.as_ref().is_some_and(|c| c.task.id == id) {
            preview = s
                .composer
                .text
                .trim_start()
                .chars()
                .take_while(|c| *c != '\n')
                .take(80)
                .collect::<String>();
            if preview.is_empty() {
                "New session"
            } else {
                &preview
            }
        } else {
            &draft.title
        };
        let name = s
            .projects
            .name_for(draft.project.as_deref())
            .unwrap_or("Personal");
        let active = s.current.as_ref().is_some_and(|t| t.task.id == id);
        items = items.child(
            shell::inbox_card(title, name, &format!("parked-{id}"), active, None)
                .on_secondary_press(move |s: &mut Workspace, p, _| {
                    s.new_drafts.menu = Some((target.clone(), p))
                })
                .on_press(move |s: &mut Workspace| {
                    s.inbox_drawer = false;
                    s.navigate(Some(id.clone()));
                }),
        );
    }
    items
}

pub(super) fn menu(s: &Workspace) -> Vec<El> {
    let mut overlays = vec![];
    if let Some((id, point)) = &s.new_drafts.menu
        && s.tasks.iter().any(|t| &t.id == id && t.parked)
    {
        let id = id.clone();
        let moving = id.clone();
        context_menu("parked-menu", el(), Some(*point))
            .item(
                MenuItem::new("Move to project…").on_select(move |s: &mut Workspace| {
                    s.new_drafts.menu = None;
                    crate::projects::Projects::begin_move(s, &moving);
                }),
            )
            .item(
                MenuItem::new("Discard draft").on_select(move |s: &mut Workspace| {
                    s.new_drafts.menu = None;
                    s.request(Command::DiscardParked { id: id.clone() });
                }),
            )
            .on_close(|s: &mut Workspace| s.new_drafts.menu = None)
            .build(kit(), &mut overlays);
    }
    overlays
}
