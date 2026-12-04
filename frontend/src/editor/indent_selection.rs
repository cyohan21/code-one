//! Indent selected lines with one replacement and retain every selection.
use super::indent::{leading, unit};
use rune::{Caret, Key, KeyEvent, TextEdit};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct Style {
    // Keep the detected step stable after commands change all available indentation examples.
    units: BTreeMap<String, String>,
}

pub(super) struct Edit {
    start: usize,
    end: usize,
    text: String,
    carets: Vec<Caret>,
}
impl Edit {
    pub(super) fn apply(self, field: &mut TextEdit) {
        if self.start == self.end && self.text.is_empty() {
            return;
        }
        field.undo_group(|field| {
            field.set_selection(self.start, self.end);
            field.insert(&self.text);
            field.set_carets(self.carets[0], self.carets[1..].iter().copied());
        });
    }
}

impl Style {
    pub(super) fn plan(
        &mut self,
        field: &TextEdit,
        lang: Option<&str>,
        ev: &KeyEvent,
    ) -> Option<Edit> {
        if ev.key != Key::Tab || ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || field.is_composing()
        {
            return None;
        }
        let mut carets = field.carets();
        if carets.len() == 1 && carets[0].is_empty() {
            return None;
        }
        let source = &field.text;
        let mut lines = BTreeSet::new();
        for caret in &carets {
            let (start, end) = caret.range();
            let mut at = source[..start].rfind('\n').map_or(0, |i| i + 1);
            loop {
                lines.insert(at);
                let Some(next) = source[at..].find('\n').map(|i| at + i + 1) else {
                    break;
                };
                // The end of a selection is exclusive: a following line at column one is untouched.
                if next >= end {
                    break;
                }
                at = next;
            }
        }
        let first = *lines.first()?;
        let language = lang.unwrap_or("");
        let unit = self
            .units
            .entry(language.into())
            .or_insert_with(|| unit(source, first, leading(&source[first..]), language));
        let width = if unit == "\t" { 4 } else { unit.len() };
        let inserted = if ev.mods.shift { "" } else { unit.as_str() };
        let patches: Vec<_> = lines
            .into_iter()
            .filter_map(|at| {
                let removed = if !ev.mods.shift {
                    0
                } else if source[at..].starts_with('\t') {
                    1
                } else {
                    source[at..]
                        .bytes()
                        .take(width)
                        .take_while(|c| *c == b' ')
                        .count()
                };
                (!ev.mods.shift || removed > 0).then_some((at, removed))
            })
            .collect();
        let Some(&(start, _)) = patches.first() else {
            return Some(Edit {
                start: 0,
                end: 0,
                text: String::new(),
                carets,
            });
        };
        let &(last, removed) = patches.last().unwrap();
        let end = last + removed;
        let mut text = String::with_capacity(end - start + inserted.len() * patches.len());
        let mut cursor = start;
        let mut shifts = Vec::with_capacity(patches.len() + 1);
        shifts.push(0isize);
        for &(at, removed) in &patches {
            text.push_str(&source[cursor..at]);
            text.push_str(inserted);
            cursor = at + removed;
            shifts.push(shifts.last().unwrap() + inserted.len() as isize - removed as isize);
        }
        let mapped = |point: usize| {
            let count = patches.partition_point(|(at, _)| *at <= point);
            if count == 0 {
                return point;
            }
            let (at, removed) = patches[count - 1];
            at.saturating_add_signed(shifts[count - 1])
                + inserted.len()
                + point.saturating_sub(at + removed)
        };
        for caret in &mut carets {
            caret.anchor = mapped(caret.anchor);
            caret.focus = mapped(caret.focus);
        }
        Some(Edit {
            start,
            end,
            text,
            carets,
        })
    }
}
