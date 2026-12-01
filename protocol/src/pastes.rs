//! Draft-only framing. Each size counts UTF-8 bytes, so pasted text can contain any delimiter.
use std::{borrow::Cow, fmt::Write};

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

/// Convert an outgoing draft to an ordinary message, retaining the existing picture prefix.
pub fn message(wire: &str) -> Cow<'_, str> {
    let (text, _) = crate::images::split(wire);
    let (caption, items) = split(text);
    if items.is_empty() {
        return Cow::Borrowed(wire);
    }
    let mut result = wire[..wire.len() - text.len()].to_owned();
    // Preserve a quoted image marker as literal text, including beside real attachments.
    if items[0].name.is_none() && !crate::images::split(items[0].body).1.is_empty() {
        result.push(' ');
    }
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            result.push_str("\n\n");
        }
        if let Some(name) = item.name {
            writeln!(result, "File: {name}\n").unwrap();
            for line in item.body.split_inclusive('\n') {
                result.push_str("    ");
                result.push_str(line);
            }
        } else {
            result.push_str(item.body);
        }
    }
    if !caption.is_empty() {
        result.push_str("\n\n");
        result.push_str(caption);
    }
    Cow::Owned(result)
}

#[cfg(test)]
mod tests {
    use super::*;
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
