//! A bounded unified line diff. Compute on an explicit review, retain just displayable rows.
use super::view::{button, small};
use crate::Workspace;
use imara_diff::{Algorithm, Diff, InternedInput};
use rune::{Color, El, ScrollSpec, TextStyle, col, row, text};
const BYTES: usize = 8 * 1024 * 1024;
const LINES: usize = 200_000;
const ROWS: usize = 2_048;
const PAGE: usize = 40;
const CONTEXT: u32 = 2;

pub(crate) struct ChangeSet {
    lines: Vec<Line>,
    added: usize,
    removed: usize,
    more: bool,
    error: Option<String>,
}
struct Line {
    before: Option<u32>,
    after: Option<u32>,
    mark: char,
    text: String,
}
impl ChangeSet {
    pub(crate) fn new(old: &str, new: &str) -> Self {
        let mut out = Self {
            lines: vec![],
            added: 0,
            removed: 0,
            more: false,
            error: None,
        };
        if old == new {
            return out;
        }
        if old.len().max(new.len()) > BYTES
            || old.split_inclusive('\n').take(LINES + 1).count() > LINES
            || new.split_inclusive('\n').take(LINES + 1).count() > LINES
        {
            out.error=Some("Line review supports up to 8 MiB and 200,000 lines per version. The full file is available in Source.".into());
            return out;
        }
        let input = InternedInput::new(old, new);
        let diff = Diff::compute(Algorithm::Histogram, &input);
        let (mut end_a, mut end_b) = (0, 0);
        let mut first = true;
        for h in diff.hunks() {
            out.removed += h.before.len();
            out.added += h.after.len();
            if out.lines.len() == ROWS {
                out.more = true;
                continue;
            }
            let gap = h.before.start - end_a;
            if first || gap > 2 * CONTEXT {
                if !first {
                    for i in 0..CONTEXT {
                        out.push(
                            Some(end_a + i),
                            Some(end_b + i),
                            ' ',
                            input.interner[input.before[(end_a + i) as usize]],
                        );
                    }
                }
                let ctx = gap.min(CONTEXT);
                out.push(
                    None,
                    None,
                    '@',
                    &format!("Lines {} → {}", h.before.start + 1, h.after.start + 1),
                );
                for i in 0..ctx {
                    let a = h.before.start - ctx + i;
                    let b = h.after.start - ctx + i;
                    out.push(
                        Some(a),
                        Some(b),
                        ' ',
                        input.interner[input.before[a as usize]],
                    );
                }
            } else {
                for i in 0..gap {
                    out.push(
                        Some(end_a + i),
                        Some(end_b + i),
                        ' ',
                        input.interner[input.before[(end_a + i) as usize]],
                    );
                }
            }
            first = false;
            end_a = h.before.end;
            end_b = h.after.end;
            for a in h.before {
                if out.lines.len() == ROWS {
                    out.more = true;
                    break;
                }
                out.push(Some(a), None, '−', input.interner[input.before[a as usize]]);
            }
            for b in h.after {
                if out.lines.len() == ROWS {
                    out.more = true;
                    break;
                }
                out.push(None, Some(b), '+', input.interner[input.after[b as usize]]);
            }
        }
        if !out.more {
            for i in 0..CONTEXT.min(input.before.len() as u32 - end_a) {
                out.push(
                    Some(end_a + i),
                    Some(end_b + i),
                    ' ',
                    input.interner[input.before[(end_a + i) as usize]],
                );
            }
        }
        out
    }
    fn push(&mut self, before: Option<u32>, after: Option<u32>, mark: char, source: &str) {
        if self.lines.len() == ROWS {
            self.more = true;
            return;
        }
        let (value, end) = if mark == '@' {
            (source, "")
        } else if let Some(v) = source.strip_suffix("\r\n") {
            (v, " ␍")
        } else if let Some(v) = source.strip_suffix('\n') {
            (v, "")
        } else {
            (source, " ⟨no newline⟩")
        };
        let mut chars = value.chars();
        let mut text = chars.by_ref().take(360).collect::<String>();
        if chars.next().is_some() {
            text.push('…');
        }
        text.push_str(end);
        self.lines.push(Line {
            before,
            after,
            mark,
            text,
        });
    }
    pub(crate) fn view(
        &self,
        title: &str,
        page: usize,
        on_page: impl Fn(&mut Workspace, usize) + Clone + 'static,
    ) -> El {
        let p = crate::appearance::palette();
        let mut pane = col()
            .min_w(0.)
            .grow(1.)
            .min_h(0.)
            .w_full()
            .padding(8.)
            .gap(5.);
        let mut bar = row()
            .w_full()
            .gap(6.)
            .center_y()
            .child(small(title).grow(1.));
        if let Some(msg) = &self.error {
            return pane.child(bar).child(small(msg));
        }
        if self.added + self.removed == 0 {
            return pane.child(bar).child(small("No changes"));
        }
        bar = bar.child(small(&format!("+{}  −{}", self.added, self.removed)));
        let pages = self.lines.len().div_ceil(PAGE);
        if pages > 1 {
            bar = bar.child(small(&format!("{}/{}", page + 1, pages)));
            let prev = on_page.clone();
            bar = bar
                .child(
                    button("Previous", "diff-prev")
                        .disabled(page == 0)
                        .on_press(move |s: &mut Workspace| prev(s, page.saturating_sub(1))),
                )
                .child(
                    button("Next", "diff-next")
                        .disabled(page + 1 >= pages)
                        .on_press(move |s: &mut Workspace| on_page(s, page + 1)),
                );
        }
        pane = pane.child(bar);
        if self.more {
            pane = pane.child(small("Showing the first 2,048 diff rows."));
        }
        let mut list = col()
            .w_full()
            .min_h(0.)
            .grow(1.)
            .scroll(ScrollSpec::default());
        let style = TextStyle::new(12., 400.).lh(17.).mono();
        for line in self.lines.iter().skip(page * PAGE).take(PAGE) {
            let (color, background) = match line.mark {
                '+' => (Color::p3(0.55, 0.91, 0.70), Color::p3(0.085, 0.16, 0.115)),
                '−' => (Color::p3(1., 0.67, 0.68), Color::p3(0.18, 0.105, 0.12)),
                _ => (p.text_secondary, p.card),
            };
            let number = |n: Option<u32>| n.map(|n| (n + 1).to_string()).unwrap_or_default();
            list = list.child(
                row()
                    .w_full()
                    .gap(5.)
                    .px(4.)
                    .py(2.)
                    .fill(background)
                    .child(
                        text(number(line.before))
                            .font(style)
                            .w(42.)
                            .color(p.text_secondary),
                    )
                    .child(
                        text(number(line.after))
                            .font(style)
                            .w(42.)
                            .color(p.text_secondary),
                    )
                    .child(
                        text(if line.mark == '@' {
                            "⋯".into()
                        } else {
                            line.mark.to_string()
                        })
                        .font(style)
                        .w(16.)
                        .color(color),
                    )
                    .child(
                        text(line.text.clone())
                            .font(style)
                            .grow(1.)
                            .min_w(0.)
                            .wrap()
                            .color(color),
                    ),
            );
        }
        pane.child(list)
    }
}
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Saved,
    DiskToWorking,
    SavedToDisk,
}
pub(super) struct Review {
    pub kind: Kind,
    pub diff: ChangeSet,
    pub page: usize,
}
impl super::buffer::Buffer {
    pub(super) fn compare(&mut self, kind: Kind) {
        let disk = self
            .conflict
            .as_ref()
            .and_then(|d| d["text"].as_str())
            .unwrap_or(&self.saved);
        let (old, new) = match kind {
            Kind::Saved => (&*self.saved, &*self.edit.text),
            Kind::DiskToWorking => (disk, &*self.edit.text),
            Kind::SavedToDisk => (&*self.saved, disk),
        };
        self.review = Some(Review {
            kind,
            diff: ChangeSet::new(old, new),
            page: 0,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_actual_changes_and_keeps_endings_visible() {
        let diff = ChangeSet::new("one\r\ntwo\nthree", "one\ntwo\nthree\n");
        assert_eq!((diff.added, diff.removed), (2, 2));
        assert!(
            diff.lines
                .iter()
                .any(|l| l.mark == '−' && l.text.contains('␍'))
        );
        assert!(
            diff.lines
                .iter()
                .any(|l| l.mark == '−' && l.text.contains("no newline"))
        );
        assert_eq!(ChangeSet::new("", "").added, 0);
    }
    #[test]
    fn caps_rendered_rows_while_counting_all_changed_lines() {
        let inserted = "a\n".repeat(ROWS + 30);
        let diff = ChangeSet::new("", &inserted);
        assert_eq!((diff.added, diff.removed), (ROWS + 30, 0));
        assert_eq!(diff.lines.len(), ROWS);
        assert!(diff.more);
    }
    #[test]
    fn separates_distant_hunks_and_numbers_both_versions() {
        let old = "top\na\nb\nc\nd\ne\nf\nbottom\n";
        let diff = ChangeSet::new(old, &old.replace("top", "first").replace("bottom", "last"));
        assert_eq!(diff.lines.iter().filter(|l| l.mark == '@').count(), 2);
        assert!(
            diff.lines
                .iter()
                .any(|l| l.before == Some(7) && l.text == "bottom")
        );
        assert!(
            diff.lines
                .iter()
                .any(|l| l.after == Some(7) && l.text == "last")
        );
    }
}
