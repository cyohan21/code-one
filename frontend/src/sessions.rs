//! Reconcile the open task with other clients while preserving locally typed text.
use super::*;
impl Workspace {
    /// Merge an incoming stored draft with the last acknowledged text and the live field.
    pub(super) fn update_draft(&mut self, remote: &str) {
        let Some(task) = self.current.as_ref() else {
            return;
        };
        if self.wire() == task.draft || self.wire() == remote {
            if self.wire() != remote {
                self.restore_wire(remote);
            }
            self.saved_alternative = None;
            self.current.as_mut().expect("current task").draft = remote.to_owned();
        } else if task.draft != remote {
            self.saved_alternative = Some(remote.to_owned());
        } else {
            self.saved_alternative = None;
        }
    }
    pub(super) fn archive(&mut self, id: String) {
        self.pending_archive = Some(id);
        self.finish_navigation();
    }
    pub(super) fn resolve_draft(&mut self, keep_local: bool) {
        if let (Some(saved), Some(task)) = (self.saved_alternative.take(), self.current.as_mut()) {
            if !keep_local {
                let (plain, ids) = code_one_protocol::images::split(&saved);
                self.composer = TextEdit::new(plain);
                self.pictures.draft = ids;
            }
            task.draft = saved;
            self.status.clear();
            self.save_draft();
            self.finish_navigation();
        }
    }

    pub(super) fn navigate(&mut self, target: Option<String>) {
        self.settings = None;
        self.activity = None;
        self.transcript_find.reset();
        self.navigation = Some(target);
        self.finish_navigation();
    }
    pub(super) fn finish_navigation(&mut self) {
        if self.busy || crate::pictures::uploading(self) {
            return;
        }
        if let Some(id) = self.pending_archive.as_ref() {
            if self
                .current
                .as_ref()
                .is_some_and(|c| c.task.id == *id && c.draft != self.wire())
            {
                self.save_draft();
                return;
            }
            let id = self.pending_archive.take().expect("checked above");
            self.request(Command::Archive { id });
            return;
        }
        if self.navigation.is_none() {
            return;
        }
        if self.draft_dirty() {
            self.save_draft();
            return;
        }
        match self.navigation.take().flatten() {
            Some(id) => self.request(Command::Open { id }),
            None => {
                self.permissions.new_task();
                self.reset_new_id();
                self.current = None;
                self.restore_wire("");
                self.remember();
            }
        }
    }
    pub(super) fn receive_changes(
        &mut self,
        cmd: &Command,
        revision: i64,
        inbox: bool,
        current: Option<code_one_protocol::tasks::TaskChange>,
    ) {
        self.session_revision = revision;
        if inbox {
            self.request(Command::List { archived: false });
            if self.settings == Some(settings::Page::Archive) {
                self.request(Command::List { archived: true });
            }
        }
        if let Command::Changes {
            current: Some(id), ..
        } = cmd
            && self.current.as_ref().is_some_and(|c| c.task.id == *id)
        {
            match current {
                Some(code_one_protocol::tasks::TaskChange::Updated {
                    draft,
                    history,
                    permissions,
                }) => {
                    if let Some(saved) = draft {
                        self.update_draft(&saved);
                    }
                    if history || permissions {
                        activity::refresh_if_visible(self, id);
                    }
                    if history {
                        self.request(Command::RefreshTask { id: id.clone() });
                    }
                    if permissions {
                        self.permissions_request(
                            serde_json::json!({"action":"tools.list","task":id}),
                        );
                    }
                }
                Some(code_one_protocol::tasks::TaskChange::Closed { .. }) => {
                    self.close_task();
                }
                _ => {}
            }
        }
    }
    pub(super) fn close_task(&mut self) {
        let keep = self
            .current
            .as_ref()
            .is_some_and(|c| c.draft != self.wire());
        self.current = None;
        self.transcript_find.reset();
        self.activity = None;
        self.saved_alternative = None;
        self.navigation = None;
        self.pending_archive = None;
        self.run = None;
        self.permissions.new_task();
        if keep {
            self.status = "The task closed. Your unsent text is here.".into();
        } else {
            self.restore_wire("");
        }
        self.remember();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn open_draft(saved: &str) -> Workspace {
        let mut s = Workspace::default();
        let task = Conversation {
            checkout: None,
            last_user: Some(1),
            project: None,
            latest_run: None,
            response: None,
            previous_usage: None,
            task: Task {
                id: "one".into(),
                title: "Example".into(),
                ..Default::default()
            },
            draft: saved.into(),
            messages: vec![],
            older: None,
            newer: None,
        };
        s.handle(Event::Reply(
            Box::new(Command::Open { id: "one".into() }),
            Ok(Reply::Conversation(Box::new(task))),
            true,
        ));
        s.queue.clear();
        s
    }
    #[test]
    fn passive_refresh_preserves_conflict_and_requires_an_explicit_choice() {
        let mut s = open_draft("base");
        s.composer = TextEdit::new("mine");
        let mut other = s.current.clone().unwrap();
        other.draft = "theirs".into();
        for _ in 0..2 {
            s.handle(Event::Reply(
                Box::new(Command::RefreshTask { id: "one".into() }),
                Ok(Reply::Conversation(Box::new(other.clone()))),
                true,
            ));
            s.save_draft();
            assert_eq!(s.current.as_ref().unwrap().draft, "base");
            assert_eq!(s.composer.text, "mine");
            assert_eq!(s.saved_alternative.as_deref(), Some("theirs"));
            assert!(s.queue.is_empty());
        }
        s.resolve_draft(true);
        assert!(
            matches!(s.queue.pop_front(),Some(Command::Draft{previous,text,..}) if previous=="theirs" && text=="mine")
        );
        let mut clean = open_draft("base");
        clean.update_draft("remote only");
        assert_eq!(clean.composer.text, "remote only");
        clean.save_draft();
        assert!(clean.queue.is_empty());
        clean.composer = TextEdit::new("local");
        clean.update_draft("remote again");
        clean.resolve_draft(false);
        assert_eq!(clean.composer.text, "remote again");
        assert!(clean.queue.is_empty());
    }
    #[test]
    fn a_passive_response_cannot_reopen_a_task_after_navigation() {
        let mut s = open_draft("base");
        let old = s.current.take().unwrap();
        s.composer = TextEdit::new("new work");
        s.handle(Event::Reply(
            Box::new(Command::RefreshTask { id: "one".into() }),
            Ok(Reply::Conversation(Box::new(old))),
            true,
        ));
        assert!(s.current.is_none());
        assert_eq!(s.composer.text, "new work");
    }
}
