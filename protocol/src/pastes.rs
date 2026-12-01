//! Draft framing and sent text attachment boundaries. Each size counts UTF-8 bytes, so pasted text can contain any delimiter.
use std::{borrow::Cow, fmt::Write};

pub const MAX_ATTACHMENT_BYTES: usize = 1024 * 1024;
/// Includes a full-size attachment plus room for the prompt, filenames and draft framing.
pub const MAX_DRAFT_BYTES: usize = MAX_ATTACHMENT_BYTES + 256 * 1024;
/// Includes conversation history, tool instructions and selected skills.
pub const MAX_PROVIDER_BYTES: usize = 2 * 1024 * 1024;

pub const INLINE_LIMIT: usize = 2_000;
const MARK: &str = "Pasted text\n[[code-one:paste-sizes:";

#[derive(Debug, PartialEq)]
pub struct Attachment<T> {
    pub name: Option<T>,
    pub body: T,
}

pub fn prefix(items: &[Attachment<String>]) -> String {
    if items.is_empty() {
        return String::new();
    }
    let mut out = String::from(MARK);
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        if let Some(name) = &item.name {
            write!(out, "{}:", name.len()).unwrap();
        }
        write!(out, "{}", item.body.len()).unwrap();
    }
    out.push_str("]]\n");
    for item in items {
        if let Some(name) = &item.name {
            out.push_str(name);
        }
        out.push_str(&item.body);
    }
    out
}

pub fn split(text: &str) -> (&str, Vec<Attachment<&str>>) {
    let Some(rest) = text.strip_prefix(MARK) else {
        return (text, vec![]);
    };
    let Some((sizes, mut tail)) = rest.split_once("]]\n") else {
        return (text, vec![]);
    };
    let mut items = Vec::new();
    for size in sizes.split(',') {
        let (name, size) = if let Some((name_size, size)) = size.split_once(':') {
            let Some((name, rest)) = name_size
                .parse()
                .ok()
                .and_then(|n| tail.split_at_checked(n))
            else {
                return (text, vec![]);
            };
            tail = rest;
            (Some(name), size)
        } else {
            (None, size)
        };
        let Some(n) = size
            .parse::<usize>()
            .ok()
            .filter(|&n| name.is_some() || n > INLINE_LIMIT)
        else {
            return (text, vec![]);
        };
        let Some((item, rest)) = tail.split_at_checked(n) else {
            return (text, vec![]);
        };
        items.push(Attachment { name, body: item });
        tail = rest;
    }
    (tail, items)
}

pub fn draft_fits(wire: &str) -> bool {
    if wire.len() <= MAX_ATTACHMENT_BYTES {
        return true;
    }
    wire.len() <= MAX_DRAFT_BYTES
        && split(crate::images::split(wire).0)
            .1
            .iter()
            .all(|item| item.body.len() <= MAX_ATTACHMENT_BYTES)
}

/// Indent file excerpts when the formatting fits. Always keep the complete source.
pub fn push_file_text(out: &mut String, body: &str, indent_budget: &mut usize) {
    let cost = body.split_inclusive('\n').count() * 4;
    if cost <= *indent_budget {
        *indent_budget -= cost;
        for line in body.split_inclusive('\n') {
            out.push_str("    ");
            out.push_str(line);
        }
    } else {
        out.push_str(body);
    }
}

/// Convert an outgoing draft to an ordinary message, retaining the existing picture prefix.
pub fn message(wire: &str) -> Cow<'_, str> {
    render(wire).0
}

/// Byte ranges in the visible message, excluding the leading picture references.
#[derive(Clone, Debug, Hash, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SentAttachment {
    pub name: Option<String>,
    pub start: usize,
    pub end: usize,
    pub indented: bool,
}

impl SentAttachment {
    pub fn original<'a>(&self, text: &'a str) -> Option<Cow<'a, str>> {
        let body = text.get(self.start..self.end)?;
        Some(if self.indented {
            Cow::Owned(
                body.split_inclusive('\n')
                    .map(|line| line.strip_prefix("    ").unwrap_or(line))
                    .collect(),
            )
        } else {
            Cow::Borrowed(body)
        })
    }
}

/// Recover the editable draft from a stored message that has attachment boundaries.
pub fn editable(body: &str, parts: &[SentAttachment]) -> Option<String> {
    let (text, ids) = crate::images::split(body);
    let last = parts.last()?;
    let tail = text.get(last.end..)?;
    let caption = if tail.is_empty() {
        ""
    } else {
        tail.strip_prefix("\n\n")?
    };
    let items = parts
        .iter()
        .map(|p| {
            Some(Attachment {
                name: p.name.clone(),
                body: p.original(text)?.into_owned(),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let mut draft = prefix(&items);
    draft.push_str(caption);
    Some(crate::images::wire(&draft, &ids).into_owned())
}

pub fn render(wire: &str) -> (Cow<'_, str>, Vec<SentAttachment>) {
    let (text, _) = crate::images::split(wire);
    let (caption, items) = split(text);
    if items.is_empty() {
        return (Cow::Borrowed(wire), vec![]);
    }
    let mut result = wire[..wire.len() - text.len()].to_owned();
    let offset = result.len();
    let mut parts = Vec::with_capacity(items.len());
    // Preserve a quoted image marker as literal text, including beside real attachments.
    if items[0].name.is_none() && !crate::images::split(items[0].body).1.is_empty() {
        result.push(' ');
    }
    // Reserve each file heading and separator before spending spare bytes on indentation.
    let mut indent_budget = MAX_DRAFT_BYTES.saturating_sub(wire.len() + 10 * items.len());
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            result.push_str("\n\n");
        }
        if let Some(name) = item.name {
            writeln!(result, "File: {name}\n").unwrap();
        }
        let start = result.len();
        if item.name.is_some() {
            push_file_text(&mut result, item.body, &mut indent_budget);
        } else {
            result.push_str(item.body);
        }
        parts.push(SentAttachment {
            name: item.name.map(str::to_owned),
            start: start - offset,
            end: result.len() - offset,
            indented: result.len() - start > item.body.len(),
        });
    }
    if !caption.is_empty() {
        result.push_str("\n\n");
        result.push_str(caption);
    }
    (Cow::Owned(result), parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn full_size_file_and_caption_round_trip_without_expanding_past_the_draft_budget() {
        let body = "λ\n".repeat(MAX_ATTACHMENT_BYTES / 3) + "x";
        assert_eq!(body.len(), MAX_ATTACHMENT_BYTES);
        let mut file = Attachment {
            name: Some("notes.txt".into()),
            body,
        };
        let wire = format!("{}Summarize", prefix(std::slice::from_ref(&file)));
        assert!(draft_fits(&wire));
        assert_eq!(split(&wire).1[0].body, file.body);
        assert_eq!(
            message(&wire),
            format!("File: notes.txt\n\n{}\n\nSummarize", file.body)
        );
        file.body.push('x');
        assert!(!draft_fits(&prefix(&[file])));
    }

    #[test]
    fn files_keep_names_and_complete_contents_through_reload_and_send() {
        let files = [
            Attachment {
                name: Some("日,:]].rs".into()),
                body: "fn main() {}\n".into(),
            },
            Attachment {
                name: Some("empty.txt".into()),
                body: String::new(),
            },
        ];
        let wire = format!("{}Review both", prefix(&files));
        let (caption, restored) = split(&wire);
        assert_eq!(caption, "Review both");
        for (original, restored) in files.iter().zip(&restored) {
            assert_eq!(original.name.as_deref(), restored.name);
            assert_eq!(original.body, restored.body);
        }
        assert_eq!(restored.len(), files.len());
        assert_eq!(
            message(&wire),
            "File: 日,:]].rs\n\n    fn main() {}\n\n\nFile: empty.txt\n\n\n\nReview both"
        );
    }
    #[test]
    fn arbitrary_text_and_unicode_survive_draft_and_send() {
        let items = vec![
            "日".repeat(2001),
            format!("{}{}9999]]\nraw", "a".repeat(2010), MARK),
        ];
        let framed: Vec<_> = items
            .iter()
            .cloned()
            .map(|body| Attachment { name: None, body })
            .collect();
        let wire = format!("{}caption", prefix(&framed));
        assert_eq!(
            split(&wire),
            (
                "caption",
                items
                    .iter()
                    .map(|body| Attachment {
                        name: None,
                        body: body.as_str()
                    })
                    .collect()
            )
        );
        assert_eq!(message(&wire), format!("{}\n\ncaption", items.join("\n\n")));
        assert_eq!(message(&prefix(&framed)), items.join("\n\n"));
        assert_eq!(message("ordinary text"), "ordinary text");
    }
}
