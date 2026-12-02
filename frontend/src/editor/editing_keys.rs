use rune::{Key, KeyEvent, TextEdit};

const DEFAULT_INDENT: &str = "    ";

pub(super) fn handle(edit: &mut TextEdit, ev: &KeyEvent, pairs: bool) -> bool {
    if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || edit.is_composing() {
        return false;
    }

    match &ev.key {
        Key::Enter if !ev.mods.shift => enter(edit),
        Key::Tab if !ev.mods.shift => {
            edit.insert("    ");
            true
        }
        Key::Text(text) if pairs && text.len() == 1 => insert_pair(edit, text),
        _ => false,
    }
}

pub(super) fn will_handle(edit: &TextEdit, ev: &KeyEvent, pairs: bool) -> bool {
    if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || edit.is_composing() {
        return false;
    }
    match &ev.key {
        Key::Enter | Key::Tab => !ev.mods.shift,
        Key::Text(text) if pairs && text.len() == 1 => {
            matches!(text.chars().next(), Some('(' | '[' | '{'))
                && edit.anchor == edit.focus
                && !edit.has_extra_carets()
        }
        _ => false,
    }
}

pub(super) fn skip_closer(edit: &mut TextEdit, ev: &KeyEvent) -> bool {
    if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || edit.is_composing() {
        return false;
    }
    let Key::Text(text) = &ev.key else {
        return false;
    };
    if text.len() != 1 || edit.anchor != edit.focus || edit.has_extra_carets() {
        return false;
    }
    let ch = text.chars().next().unwrap();
    if !is_closer(ch) || !edit.text[edit.focus..].starts_with(ch) {
        return false;
    }
    edit.anchor = edit.focus + ch.len_utf8();
    edit.focus = edit.anchor;
    true
}

fn enter(edit: &mut TextEdit) -> bool {
    let at = edit.focus.min(edit.anchor);
    let before = &edit.text[..at];
    let line_start = before.rfind('\n').map_or(0, |index| index + 1);
    let line = &before[line_start..];
    let indent_len = line.len() - line.trim_start_matches([' ', '\t']).len();
    let indent = &line[..indent_len];
    let prefix = line.trim_end_matches([' ', '\t']);
    let opener = prefix.chars().last();
    let after = &edit.text[at..];
    let next = after
        .split('\n')
        .next()
        .unwrap_or("")
        .chars()
        .find(|c| !c.is_whitespace());
    let unit = indent_unit(&edit.text, line_start, indent);

    if matches!(opener, Some('(' | '[' | '{'))
        && next.is_some_and(|close| matching_pair(opener.unwrap(), close))
        && edit.anchor == edit.focus
    {
        let inner = format!("{indent}{unit}");
        edit.insert(&format!("\n{inner}\n{indent}"));
        edit.anchor = at + 1 + inner.len();
        edit.focus = edit.anchor;
        return true;
    }

    let closing_line = line.trim().is_empty() && next.is_some_and(is_closer);
    let base = if closing_line && indent.ends_with(&unit) {
        &indent[..indent.len() - unit.len()]
    } else {
        indent
    };
    let block_opener = matches!(opener, Some('{' | '[' | '(' | ':'));
    let next_indent = if block_opener {
        format!("{base}{unit}")
    } else {
        base.to_owned()
    };
    edit.insert(&format!("\n{next_indent}"));
    true
}

fn insert_pair(edit: &mut TextEdit, text: &str) -> bool {
    if edit.anchor != edit.focus || edit.has_extra_carets() {
        return false;
    }
    let ch = text.chars().next().unwrap();
    let at = edit.focus;
    let Some(close) = closer(ch) else {
        return false;
    };
    edit.insert(&format!("{ch}{close}"));
    edit.anchor = at + ch.len_utf8();
    edit.focus = edit.anchor;
    true
}

fn closer(open: char) -> Option<char> {
    match open {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        _ => None,
    }
}

fn is_closer(ch: char) -> bool {
    matches!(ch, ')' | ']' | '}')
}

fn matching_pair(open: char, close: char) -> bool {
    closer(open) == Some(close)
}

fn indent_unit(text: &str, line_start: usize, indent: &str) -> String {
    if indent.contains('\t') {
        return "\t".into();
    }

    let before = &text[..line_start];
    let after = &text[line_start..];
    let neighboring_indents = before
        .lines()
        .rev()
        .take(8)
        .chain(after.lines().skip(1).take(8))
        .filter_map(|line| {
            let n = line.len() - line.trim_start_matches([' ', '\t']).len();
            (n > 0).then_some(&line[..n])
        });

    for neighbor in neighboring_indents {
        if neighbor.starts_with(indent) && neighbor.len() > indent.len() {
            return neighbor[indent.len()..].to_owned();
        }
        if indent.starts_with(neighbor) && indent.len() > neighbor.len() {
            return indent[neighbor.len()..].to_owned();
        }
    }
    DEFAULT_INDENT.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Mods;

    fn event(key: Key, shift: bool) -> KeyEvent {
        KeyEvent {
            key,
            mods: Mods {
                shift,
                ..Mods::default()
            },
        }
    }

    fn press(edit: &mut TextEdit, key: Key, shift: bool) -> bool {
        let event = event(key, shift);
        if will_handle(edit, &event, true) {
            handle(edit, &event, true)
        } else {
            false
        }
    }

    #[test]
    fn enter_indents_python_blocks_and_keeps_the_file_indent_width() {
        let mut edit = TextEdit::new("class Widget:");
        assert!(press(&mut edit, Key::Enter, false));
        assert_eq!(edit.text, "class Widget:\n    ");

        let mut two_spaces = TextEdit::new("if ready:\n  pass\nif next:");
        assert!(press(&mut two_spaces, Key::Enter, false));
        assert_eq!(two_spaces.text, "if ready:\n  pass\nif next:\n  ");
    }

    #[test]
    fn enter_inside_a_brace_pair_creates_an_indented_body_and_aligned_close() {
        let mut edit = TextEdit::new("fn main() {}");
        edit.anchor = edit.text.len() - 1;
        edit.focus = edit.anchor;

        assert!(press(&mut edit, Key::Enter, false));
        assert_eq!(edit.text, "fn main() {\n    \n}");
        assert_eq!(&edit.text[..edit.focus], "fn main() {\n    ");
    }

    #[test]
    fn enter_before_a_closing_brace_dedents_the_new_line() {
        let mut edit = TextEdit::new("{\n    }");
        edit.anchor = edit.text.len() - 1;
        edit.focus = edit.anchor;

        assert!(press(&mut edit, Key::Enter, false));
        assert_eq!(edit.text, "{\n    \n}");
        assert_eq!(&edit.text[..edit.focus], "{\n    \n");
    }

    #[test]
    fn brackets_auto_close_and_typing_the_close_skips_over_it() {
        let mut edit = TextEdit::new("call");
        assert!(press(&mut edit, Key::Text("(".into()), true));
        assert_eq!(edit.text, "call()");
        assert_eq!(edit.focus, 5);

        let close = event(Key::Text(")".into()), true);
        assert!(skip_closer(&mut edit, &close));
        assert_eq!(edit.focus, 6);
        assert_eq!(edit.text, "call()");
    }
}
