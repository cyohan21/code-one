use super::*;

const DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
#[derive(Default, Copy, Clone, Eq, PartialEq)]
enum Frequency {
    #[default]
    Once,
    Interval,
    Daily,
    Weekly,
    Cron,
}
pub(super) struct Form {
    open: bool,
    name: TextEdit,
    prompt: TextEdit,
    interval: TextEdit,
    cron: TextEdit,
    at: TextEdit,
    time: TextEdit,
    zone: TextEdit,
    frequency: Frequency,
    weekday: usize,
    attached: Vec<String>,
}
impl Default for Form {
    fn default() -> Self {
        Self {
            open: false,
            name: Default::default(),
            prompt: Default::default(),
            interval: TextEdit::new("15 minutes"),
            cron: TextEdit::new("0 9 * * 1-5"),
            at: Default::default(),
            time: TextEdit::new("09:00"),
            zone: TextEdit::new("UTC"),
            frequency: Frequency::Once,
            weekday: 0,
            attached: vec![],
        }
    }
}
impl Form {
    fn request(&self) -> Value {
        let trigger = match self.frequency {
            Frequency::Cron => {
                json!({"type":"cron","expression":self.cron.text.trim(),"timezone":self.zone.text.trim()})
            }
            Frequency::Interval => json!({"type":"interval","every":self.interval.text.trim()}),
            Frequency::Once => json!({"type":"once","at":self.at.text.trim()}),
            Frequency::Daily => {
                json!({"type":"daily","time":self.time.text.trim(),"timezone":self.zone.text.trim()})
            }
            Frequency::Weekly => {
                json!({"type":"weekly","weekday":self.weekday+1,"time":self.time.text.trim(),"timezone":self.zone.text.trim()})
            }
        };
        json!({"action":"automations.create","name":self.name.text.trim(),"prompt":self.prompt.text,"skills":self.attached,"trigger":trigger})
    }
    fn ready(&self) -> bool {
        !self.name.text.trim().is_empty()
            && !self.prompt.text.trim().is_empty()
            && match self.frequency {
                Frequency::Cron => {
                    !self.cron.text.trim().is_empty() && !self.zone.text.trim().is_empty()
                }
                Frequency::Interval => !self.interval.text.trim().is_empty(),
                Frequency::Once => !self.at.text.trim().is_empty(),
                _ => !self.time.text.trim().is_empty() && !self.zone.text.trim().is_empty(),
            }
    }
}
impl Management {
    fn schedule_form(&self) -> El {
        let f = &self.schedule;
        let mut form = card()
            .child(title("New automation"))
            .child(field(
                &f.name,
                "schedule-name",
                "Name",
                "Morning review",
                self.busy,
                |m| &mut m.schedule.name,
            ))
            .child(field(
                &f.prompt,
                "schedule-prompt",
                "Instructions",
                "What should the agent do?",
                self.busy,
                |m| &mut m.schedule.prompt,
            ));
        let mut choices = row().gap(6.).flex_wrap();
        for (kind, name) in [
            (Frequency::Once, "Once"),
            (Frequency::Interval, "Interval"),
            (Frequency::Daily, "Daily"),
            (Frequency::Weekly, "Weekly"),
            (Frequency::Cron, "Cron"),
        ] {
            let caption = if f.frequency == kind {
                format!("✓ {name}")
            } else {
                name.to_string()
            };
            choices = choices.child(
                button(&caption, &format!("frequency-{name}"))
                    .disabled(self.busy)
                    .on_press(move |s: &mut Workspace| s.management.schedule.frequency = kind),
            );
        }
        form = form.child(label("Repeat")).child(choices);
        if f.frequency == Frequency::Once {
            form = form.child(field(
                &f.at,
                "schedule-at",
                "Date and time (UTC)",
                "YYYY-MM-DD HH:MM",
                self.busy,
                |m| &mut m.schedule.at,
            ));
        } else if f.frequency == Frequency::Interval {
            form = form.child(field(
                &f.interval,
                "schedule-interval",
                "Repeat every",
                "15 minutes",
                self.busy,
                |m| &mut m.schedule.interval,
            ));
        } else {
            if f.frequency == Frequency::Weekly {
                form = form.child(label("Day of week")).child(
                    button(DAYS[f.weekday], "schedule-weekday")
                        .disabled(self.busy)
                        .on_press(|s: &mut Workspace| {
                            let f = &mut s.management.schedule;
                            f.weekday = (f.weekday + 1) % 7;
                        }),
                );
            }
            if f.frequency == Frequency::Cron {
                form = form
                    .child(field(
                        &f.cron,
                        "schedule-cron",
                        "Cron expression",
                        "0 9 * * 1-5",
                        self.busy,
                        |m| &mut m.schedule.cron,
                    ))
                    .child(label("Minute · hour · day of month · month · weekday"));
            } else {
                form = form.child(field(
                    &f.time,
                    "schedule-time",
                    "Time",
                    "09:00",
                    self.busy,
                    |m| &mut m.schedule.time,
                ));
            }
            form = form.child(field(
                &f.zone,
                "schedule-zone",
                "Time zone",
                "America/Denver",
                self.busy,
                |m| &mut m.schedule.zone,
            ));
        }
        let skills = items(&self.snapshot, "skills");
        if !skills.is_empty() {
            form = form.child(label("Attached skills"));
        }
        for skill in skills {
            let name = string(skill, "name").to_owned();
            let on = f.attached.contains(&name);
            let caption = if on {
                format!("✓ {name}")
            } else {
                format!("+ {name}")
            };
            form = form.child(
                button(&caption, &format!("attach-{name}"))
                    .disabled(self.busy)
                    .on_press(move |s: &mut Workspace| {
                        let attached = &mut s.management.schedule.attached;
                        if let Some(i) = attached.iter().position(|n| n == &name) {
                            attached.remove(i);
                        } else {
                            attached.push(name.clone());
                        }
                    }),
            );
        }
        form.child(
            row()
                .gap(6.)
                .child(
                    button("Create automation", "schedule-create")
                        .disabled(self.busy || !f.ready())
                        .on_press(|s: &mut Workspace| {
                            let Some((provider,id))=s.providers.selection() else {s.management.error="Select a connected model for this automation.".into();return;};
                            let mut r=s.management.schedule.request();
                            r["model"]=json!({"provider":provider,"id":id,"host":s.providers.selection_host()});
                            send(s,r)
                        }),
                )
                .child(
                    button("Cancel", "schedule-cancel")
                        .disabled(self.busy)
                        .on_press(|s: &mut Workspace| s.management.schedule = Default::default()),
                ),
        )
    }
    pub(super) fn schedules_view(&self) -> El {
        let mut view = col().w_full().gap(16.);
        if self.schedule.open {
            view = view.child(self.schedule_form());
        } else {
            view = view.child(
                button("New automation", "schedule-new")
                    .disabled(self.busy)
                    .on_press(|s: &mut Workspace| s.management.schedule.open = true),
            );
        }
        if items(&self.snapshot, "schedules").is_empty() && !self.snapshot.is_null() {
            view = view.child(label("No scheduled automations."));
        }
        for item in items(&self.snapshot, "schedules") {
            let id = string(item, "id");
            let status = string(item, "status");
            let mut actions = row().gap(6.);
            if status != "completed" {
                let (caption, action) = if status == "paused" {
                    ("Resume", "automations.resume")
                } else {
                    ("Pause", "automations.pause")
                };
                let req = json!({"action":action,"id":id});
                actions = actions.child(
                    button(caption, &format!("schedule-toggle-{id}"))
                        .disabled(self.busy)
                        .on_press(move |s: &mut Workspace| send(s, req.clone())),
                );
            }
            actions = actions.child(confirm_action(
                self,
                id,
                "Delete",
                "Confirm delete",
                json!({"action":"automations.delete","id":id}),
            ));
            let mut tile = card()
                .child(title(string(item, "name")))
                .child(label(trigger_caption(&item["trigger"])))
                .child(label(string(item, "prompt")));
            if let Some(next) = item["next"].as_str() {
                tile = tile.child(label(format!("Next run • {next}")));
            } else {
                tile = tile.child(label(if status == "paused" {
                    "Paused"
                } else {
                    "Completed"
                }));
            }
            view = view.child(tile.child(actions));
        }
        view = view.child(title("Run history"));
        if !self.result.is_null() {
            let outcome = &self.result["outcome"];
            let body = ["output", "error", "reason", "summary"]
                .into_iter()
                .find_map(|k| outcome[k].as_str())
                .unwrap_or("Running…");
            view = view.child(
                card()
                    .child(title(string(&self.result, "name")))
                    .child(label(string(&self.result, "started")))
                    .child(title(body))
                    .child(
                        button("Close result", "result-close")
                            .on_press(|s: &mut Workspace| s.management.result = Value::Null),
                    ),
            );
        }
        let history = items(&self.snapshot, "history");
        if history.is_empty() && !self.snapshot.is_null() {
            view = view.child(label("No runs on this page."));
        }
        for run in history {
            let id = string(run, "id").to_owned();
            let state = run["outcome"].as_str().unwrap_or("running");
            let caption = if !run["seen"].as_bool().unwrap_or(false) && state != "running" {
                "View unread result"
            } else {
                "View run"
            };
            view = view.child(
                card()
                    .child(title(string(run, "name")))
                    .child(label(format!("{} • {state}", string(run, "started"))))
                    .child(
                        button(caption, &format!("run-{id}"))
                            .disabled(self.busy)
                            .on_press(move |s: &mut Workspace| {
                                send(s, json!({"action":"automations.result","id":id}))
                            }),
                    ),
            );
        }
        let mut nav = row().gap(8.);
        if self.before.is_some() {
            nav = nav.child(
                button("Latest runs", "runs-latest")
                    .disabled(self.busy)
                    .on_press(|s: &mut Workspace| {
                        s.management.before = None;
                        s.management.result = Value::Null;
                        send(s, json!({"action":"automations.list"}));
                    }),
            );
        }
        if self.snapshot["has_more"] == true
            && let Some(cursor) = history.last().and_then(|r| r["cursor"].as_i64())
        {
            nav = nav.child(
                button("Older runs", "runs-older")
                    .disabled(self.busy)
                    .on_press(move |s: &mut Workspace| {
                        s.management.before = Some(cursor);
                        s.management.result = Value::Null;
                        send(s, json!({"action":"automations.list"}));
                    }),
            );
        }
        view.child(nav)
    }
}
fn trigger_caption(trigger: &Value) -> String {
    let hour = trigger["hour"].as_u64().unwrap_or(0);
    let minute = trigger["minute"].as_u64().unwrap_or(0);
    let freq = match string(trigger, "type") {
        "cron" => {
            return format!(
                "{} · {}",
                string(trigger, "expression"),
                string(trigger, "timezone")
            );
        }
        "interval" => {
            let seconds = trigger["seconds"].as_i64().unwrap_or_default();
            let (unit, size) = [
                ("week", 604800),
                ("day", 86400),
                ("hour", 3600),
                ("minute", 60),
                ("second", 1),
            ]
            .into_iter()
            .find(|(_, size)| seconds % size == 0)
            .unwrap();
            let count = seconds / size;
            return format!("Every {count} {unit}{}", if count == 1 { "" } else { "s" });
        }
        "weekly" => trigger["weekday"]
            .as_u64()
            .and_then(|n| n.checked_sub(1))
            .and_then(|n| DAYS.get(n as usize))
            .copied()
            .unwrap_or("Weekly"),
        "daily" => "Daily",
        _ => return "Once".into(),
    };
    format!(
        "{freq} • {hour:02}:{minute:02} {}",
        string(trigger, "timezone")
    )
}
