//! Draft-only framing. Each size counts UTF-8 bytes, so pasted text can contain any delimiter.
use std::{borrow::Cow, fmt::Write};

pub const INLINE_LIMIT: usize = 2_000;
const MARK: &str = "Pasted text\n[[code-one:paste-sizes:";

pub fn prefix(items: &[String]) -> String {
    if items.is_empty() {
        return String::new();
    }
    let mut out = String::from(MARK);
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write!(out, "{}", item.len()).unwrap();
    }
    out.push_str("]]\n");
    for item in items {
        out.push_str(item);
    }
    out
}

pub fn split(text: &str) -> (&str, Vec<&str>) {
    let Some(rest) = text.strip_prefix(MARK) else {
        return (text, vec![]);
    };
    let Some((sizes, mut tail)) = rest.split_once("]]\n") else {
        return (text, vec![]);
    };
    if sizes.len() > 1024 {
        return (text, vec![]);
    }
    let mut items = Vec::new();
    for size in sizes.split(',') {
        let Some(n) = size.parse::<usize>().ok().filter(|&n| n > INLINE_LIMIT) else {
            return (text, vec![]);
        };
        let Some((item, rest)) = tail.split_at_checked(n) else {
            return (text, vec![]);
        };
        items.push(item);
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
    if !crate::images::split(items[0]).1.is_empty() {
        result.push(' ');
    }
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            result.push_str("\n\n");
        }
        result.push_str(item);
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
    fn arbitrary_text_and_unicode_survive_draft_and_send() {
        let items = vec![
            "日".repeat(2001),
            format!("{}{}9999]]\nraw", "a".repeat(2010), MARK),
        ];
        let wire = format!("{}caption", prefix(&items));
        assert_eq!(
            split(&wire),
            ("caption", items.iter().map(String::as_str).collect())
        );
        assert_eq!(message(&wire), format!("{}\n\ncaption", items.join("\n\n")));
        assert_eq!(message(&prefix(&items)), items.join("\n\n"));
        assert_eq!(message("ordinary text"), "ordinary text");
    }
}
