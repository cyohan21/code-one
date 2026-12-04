use super::*;
use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, Timelike};
use rune_kit::{Popover, Select};

pub(super) struct Picker {
    target: Option<String>,
    date: NaiveDate,
    month: NaiveDate,
    hour: u32,
    minute: u32,
    hour_open: bool,
    minute_open: bool,
}
impl Picker {
    fn new(target: Option<String>, value: &str) -> Self {
        let now = Local::now().naive_local();
        let date = NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M").unwrap_or(now);
        Self {
            target,
            date: date.date(),
            month: date.date().with_day(1).unwrap(),
            hour: date.hour(),
            minute: date.minute(),
            hour_open: false,
            minute_open: false,
        }
    }
    fn value(&self) -> String {
        format!(
            "{} {:02}:{:02}",
            self.date.format("%Y-%m-%d"),
            self.hour,
            self.minute
        )
    }
}
impl Management {
    pub(super) fn deadline_button(
        &self,
        target: Option<&str>,
        caption: &str,
        value: &str,
        overlays: &mut Vec<El>,
    ) -> El {
        let key = format!("todo-date-{}", target.unwrap_or("new"));
        let open_target = target.map(str::to_owned);
        let initial = value.to_owned();
        let trigger = button(caption, &key)
            .label("Choose due date and time")
            .disabled(self.busy)
            .on_press(move |s: &mut Workspace| {
                s.management.error.clear();
                s.management.deadline_picker = Some(Picker::new(open_target.clone(), &initial));
            });
        let picker = self
            .deadline_picker
            .as_ref()
            .filter(|picker| picker.target.as_deref() == target);
        let mut popup = Popover::new(key)
            .title("Due date")
            .trigger(trigger)
            .open(picker.is_some())
            .on_close(|s: &mut Workspace| s.management.deadline_picker = None);
        let mut time_overlays = Vec::new();
        if let Some(picker) = picker {
            popup = popup.child(
                rune_kit::popover::fit_scroll(self.deadline_calendar(picker, &mut time_overlays))
                    .max_h(420.),
            );
        }
        let trigger = popup.build(crate::appearance::kit(), overlays);
        overlays.extend(time_overlays);
        trigger
    }

    fn deadline_calendar(&self, picker: &Picker, overlays: &mut Vec<El>) -> El {
        let p = crate::appearance::palette();
        let mut body = col().gap(6.).w(280.);
        let mut shortcuts = row().gap(8.);
        for (caption, days) in [("Today", 0), ("Tomorrow", 1), ("Next week", 7)] {
            shortcuts = shortcuts.child(button(caption, &format!("due-shortcut-{days}")).on_press(
                move |s: &mut Workspace| {
                    if let Some(picker) = &mut s.management.deadline_picker {
                        picker.date = Local::now().date_naive() + Duration::days(days);
                        picker.month = picker.date.with_day(1).unwrap();
                    }
                },
            ));
        }
        body = body.child(shortcuts);
        let mut header = row().w_full().center_y().gap(8.);
        header = header
            .child(
                button("‹", "due-prev-month")
                    .label("Previous month")
                    .size(30., 30.)
                    .on_press(|s: &mut Workspace| shift_month(s, -1)),
            )
            .child(
                text(picker.month.format("%B %Y").to_string())
                    .color(p.text)
                    .font(tok::type_::BODY)
                    .grow(1.)
                    .center(),
            )
            .child(
                button("›", "due-next-month")
                    .label("Next month")
                    .size(30., 30.)
                    .on_press(|s: &mut Workspace| shift_month(s, 1)),
            );
        body = body.child(header);
        let mut weekdays = row().gap(4.);
        for day in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"] {
            weekdays = weekdays.child(
                text(day)
                    .font(tok::type_::LABEL)
                    .color(p.text_secondary)
                    .w(36.)
                    .center(),
            );
        }
        body = body.child(weekdays);
        let offset = picker.month.weekday().num_days_from_monday() as i64;
        let next = picker
            .month
            .checked_add_months(chrono::Months::new(1))
            .unwrap();
        let weeks = (offset + (next - picker.month).num_days() + 6) / 7;
        for week in 0..weeks {
            let mut cells = row().gap(4.);
            for day in 0..7 {
                let date = picker.month + Duration::days(week * 7 + day - offset);
                if date.month() != picker.month.month() {
                    cells = cells.child(el().size(36., 32.));
                    continue;
                }
                let selected = date == picker.date;
                cells = cells.child(
                    el().key(format!("due-day-{date}"))
                        .role("button")
                        .label(date.format("%A, %B %-d, %Y").to_string())
                        .focusable(true)
                        .size(36., 32.)
                        .center()
                        .radius(6.)
                        .fill(if selected { p.control_off } else { p.bg })
                        .hover(p.hover)
                        .press(p.press)
                        .child(
                            text(date.day().to_string())
                                .font(tok::type_::LABEL)
                                .color(if selected { p.indicator } else { p.text }),
                        )
                        .on_press(move |s: &mut Workspace| {
                            if let Some(picker) = &mut s.management.deadline_picker {
                                picker.date = date;
                            }
                        }),
                );
            }
            body = body.child(cells);
        }
        let hours: Vec<String> = (0..24).map(|v| format!("{v:02}")).collect();
        let minutes: Vec<String> = (0..60).map(|v| format!("{v:02}")).collect();
        let hour = Select::new("due-hour", &hours)
            .label("Hour")
            .current(Some(&format!("{:02}", picker.hour)))
            .open(picker.hour_open)
            .on_toggle(|s: &mut Workspace| {
                if let Some(p) = &mut s.management.deadline_picker {
                    p.hour_open = !p.hour_open;
                    p.minute_open = false;
                }
            })
            .on_close(|s: &mut Workspace| {
                if let Some(p) = &mut s.management.deadline_picker {
                    p.hour_open = false;
                }
            })
            .on_choose(|s: &mut Workspace, value, _| {
                if let Some(p) = &mut s.management.deadline_picker {
                    p.hour = value.parse().unwrap_or(0);
                    p.hour_open = false;
                }
            })
            .build(crate::appearance::kit(), overlays);
        let minute = Select::new("due-minute", &minutes)
            .label("Minute")
            .current(Some(&format!("{:02}", picker.minute)))
            .open(picker.minute_open)
            .on_toggle(|s: &mut Workspace| {
                if let Some(p) = &mut s.management.deadline_picker {
                    p.minute_open = !p.minute_open;
                    p.hour_open = false;
                }
            })
            .on_close(|s: &mut Workspace| {
                if let Some(p) = &mut s.management.deadline_picker {
                    p.minute_open = false;
                }
            })
            .on_choose(|s: &mut Workspace, value, _| {
                if let Some(p) = &mut s.management.deadline_picker {
                    p.minute = value.parse().unwrap_or(0);
                    p.minute_open = false;
                }
            })
            .build(crate::appearance::kit(), overlays);
        body = body.child(
            row()
                .w_full()
                .center_y()
                .gap(8.)
                .child(label("Local time").grow(1.))
                .child(hour)
                .child(label(":"))
                .child(minute),
        );
        if !self.error.is_empty() {
            body = body.child(
                text(self.error.clone())
                    .font(tok::type_::LABEL)
                    .color(p.text)
                    .wrap()
                    .role("alert"),
            );
        }
        body.child(
            row()
                .w_full()
                .gap(8.)
                .child(
                    button("Clear date", "due-clear")
                        .disabled(self.busy)
                        .on_press(|s: &mut Workspace| apply(s, true)),
                )
                .child(el().grow(1.))
                .child(
                    button("Apply", "due-apply")
                        .disabled(self.busy)
                        .on_press(|s: &mut Workspace| apply(s, false)),
                ),
        )
    }
}
fn shift_month(s: &mut Workspace, delta: i32) {
    if let Some(picker) = &mut s.management.deadline_picker {
        let index = picker.month.year() * 12 + picker.month.month0() as i32 + delta;
        if let Some(month) =
            NaiveDate::from_ymd_opt(index.div_euclid(12), index.rem_euclid(12) as u32 + 1, 1)
        {
            picker.month = month;
        }
    }
}
fn apply(s: &mut Workspace, clear: bool) {
    let Some(picker) = &s.management.deadline_picker else {
        return;
    };
    let target = picker.target.clone();
    let value = if clear { String::new() } else { picker.value() };
    match super::tasks::local_deadline(&value) {
        Ok(due) => {
            if let Some(id) = target {
                send(s, json!({"action":"tasks.set_due","id":id,"due_at":due}));
            } else {
                s.management.task_due = TextEdit::new(value);
                s.management.deadline_picker = None;
            }
        }
        Err(error) => s.management.error = error,
    }
}
