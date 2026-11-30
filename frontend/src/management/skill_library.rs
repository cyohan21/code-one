use super::*;
impl Management {
    pub(super) fn skills_view(&self) -> El {
        let mut view = col().gap(10.).w_full();
        view=view.child(card()
            .child(title("Register a skill"))
            .child(field(&self.name,"skill-name","Name","review-notes",self.busy,|m|&mut m.name))
            .child(field(&self.path,"skill-path","Skill file","/path/to/SKILL.md",self.busy,|m|&mut m.path))
            .child(button("Register skill","skill-register")
                .disabled(self.busy || self.name.text.trim().is_empty() || self.path.text.trim().is_empty())
                .on_press(|s:&mut Workspace|send(s,json!({"action":"skills.register","name":s.management.name.text.trim(),"path":s.management.path.text.trim()})))));
        let selected = items(&self.snapshot, "selected");
        let skills = items(&self.snapshot, "skills");
        if skills.is_empty() && !self.snapshot.is_null() {
            view = view.child(label("No registered skills."));
        }
        for skill in skills {
            let name = string(skill, "name").to_owned();
            let mut actions = row().gap(6.).center_y();
            if self.project.is_some() {
                let enabled = selected.iter().any(|s| s.as_str() == Some(&name));
                let n = name.clone();
                actions = actions.child(
                    button(
                        if enabled {
                            "Disable for project"
                        } else {
                            "Enable for project"
                        },
                        &format!("skill-project-{name}"),
                    )
                    .disabled(self.busy)
                    .on_press(move |s: &mut Workspace| {
                        send(
                            s,
                            json!({"action":"skills.project","name":n,"enabled":!enabled}),
                        )
                    }),
                );
            }
            actions = actions.child(confirm_action(
                self,
                &name,
                "Unregister",
                "Confirm unregister",
                json!({"action":"skills.unregister","name":name}),
            ));
            view = view.child(
                card()
                    .child(title(format!("${{{name}}}")))
                    .child(label(string(skill, "path")))
                    .child(actions),
            );
        }
        view
    }
}
