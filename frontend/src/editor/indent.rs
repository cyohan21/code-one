//! Deterministic language-aware Enter/Tab indentation shared by source and notebook editors.
use super::indent_lex::{context, opener};
use rune::{Key, KeyEvent, TextEdit};

pub(super) struct Edit {
    start: usize,
    end: usize,
    text: String,
    caret: usize,
}
impl Edit {
    pub(super) fn apply(self, edit: &mut TextEdit) {
        edit.undo_group(|edit| {
            edit.set_selection(self.start, self.end);
            edit.insert(&self.text);
            edit.set_selection(self.caret, self.caret);
        });
    }
}

pub(super) fn plan(edit: &TextEdit, lang: Option<&str>, ev: &KeyEvent) -> Option<Edit> {
    if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || edit.is_composing() || edit.has_extra_carets()
    {
        return None;
    }
    if !matches!(ev.key, Key::Enter | Key::Tab)
        && !matches!(&ev.key, Key::Text(t) if t.len() == 1 && opener(t.as_bytes()[0]).is_some())
    {
        return None;
    }
    let lang = lang.unwrap_or("");
    let start = edit.anchor.min(edit.focus);
    let end = edit.anchor.max(edit.focus);
    let line_start = edit.text[..start].rfind('\n').map_or(0, |i| i + 1);
    let line = &edit.text[line_start..start];
    let indent = leading(line);
    let unit = unit(&edit.text, line_start, indent, lang);
    if ev.key == Key::Tab && (!ev.mods.shift || start == end) {
        let (from, text) = if ev.mods.shift {
            if !line.trim().is_empty() {
                return None;
            }
            (start - remove_width(indent, &unit), String::new())
        } else {
            (start, unit)
        };
        return Some(Edit {
            start: from,
            end,
            caret: from + text.len(),
            text,
        });
    }
    if ev.mods.shift && ev.key == Key::Enter {
        return None;
    }
    let enter = ev.key == Key::Enter;
    let closer = match &ev.key {
        Key::Text(t) if start == end && line.trim().is_empty() && t.len() == 1 => t.as_bytes()[0],
        _ => 0,
    };
    if !enter && opener(closer).is_none() {
        return None;
    }
    let brace = braces(lang);
    let ctx = context(&edit.text, start, lang);
    if !enter {
        if !brace || ctx.literal {
            return None;
        }
        let (_, pos) = ctx
            .opens
            .last()
            .filter(|(ch, _)| Some(*ch) == opener(closer))?;
        let open_start = edit.text[..*pos].rfind('\n').map_or(0, |i| i + 1);
        let base = leading(&edit.text[open_start..*pos]);
        if base.len() >= indent.len() {
            return None;
        }
        let text = format!("{base}{}", closer as char);
        return Some(Edit {
            start: line_start,
            end,
            caret: line_start + text.len(),
            text,
        });
    }
    let code = ctx.code.trim_end();
    let tail = &edit.text[end..];
    let eol = if (line_start >= 2 && edit.text.as_bytes()[line_start - 2] == b'\r')
        || edit.text.as_bytes().get(end) == Some(&b'\r')
    {
        "\r\n"
    } else {
        "\n"
    };
    let last = code.as_bytes().last().copied().unwrap_or(0);
    let opens = !ctx.literal
        && ((brace && matches!(last, b'{' | b'[' | b'(')) || keyword_block(code, lang));
    let inner = if opens {
        format!("{indent}{unit}")
    } else {
        indent.to_owned()
    };
    let mut text = format!("{eol}{inner}");
    let caret = start + text.len();
    if opens && start == end && tail.as_bytes().first().and_then(|c| opener(*c)) == Some(last) {
        text.push_str(&format!("{eol}{indent}"));
    }
    Some(Edit {
        start,
        end,
        text,
        caret,
    })
}

fn leading(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}
fn remove_width(indent: &str, unit: &str) -> usize {
    if indent.ends_with('\t') {
        1
    } else {
        indent.len().min(unit.len())
    }
}
fn braces(lang: &str) -> bool {
    matches!(
        lang,
        "c" | "cpp"
            | "objective-cpp"
            | "rust"
            | "javascript"
            | "jsx"
            | "typescript"
            | "tsx"
            | "angular-ts"
            | "java"
            | "csharp"
            | "go"
            | "swift"
            | "kotlin"
            | "kts"
            | "scala"
            | "groovy"
            | "dart"
            | "php"
            | "css"
            | "scss"
            | "less"
            | "json"
            | "jsonc"
            | "json5"
            | "jsonl"
            | "graphql"
            | "hcl"
            | "tf"
            | "tfvars"
            | "protobuf"
            | "solidity"
            | "glsl"
            | "hlsl"
            | "wgsl"
            | "zig"
            | "python"
            | "gdscript"
            | "ruby"
            | "lua"
            | "sh"
            | "bash"
            | "zsh"
            | "powershell"
    )
}
fn keyword_block(code: &str, lang: &str) -> bool {
    let mut words = code.split_whitespace();
    let first = words.next().unwrap_or("");
    let last = code.split_whitespace().last().unwrap_or("");
    match lang {
        "python" | "gdscript" => {
            code.ends_with(':')
                && matches!(
                    first,
                    "def"
                        | "class"
                        | "if"
                        | "elif"
                        | "else:"
                        | "for"
                        | "while"
                        | "try:"
                        | "except"
                        | "except:"
                        | "finally:"
                        | "with"
                        | "async"
                        | "match"
                        | "case"
                        | "func"
                )
        }
        "ruby" => {
            matches!(
                first,
                "def"
                    | "class"
                    | "module"
                    | "if"
                    | "unless"
                    | "case"
                    | "while"
                    | "until"
                    | "for"
                    | "begin"
                    | "else"
                    | "elsif"
                    | "rescue"
                    | "ensure"
            ) || last == "do"
                || (code.contains(" do |") && code.ends_with('|'))
        }
        "lua" => {
            matches!(first, "function" | "repeat" | "else")
                || code.starts_with("local function ")
                || matches!(last, "then" | "do")
        }
        "sh" | "bash" | "zsh" => matches!(last, "then" | "do" | "else"),
        _ => false,
    }
}
fn unit(text: &str, line_start: usize, indent: &str, lang: &str) -> String {
    if indent.contains('\t') {
        return "\t".into();
    }
    let mut width = if indent.len() <= 8 { indent.len() } else { 0 };
    for line in text[..line_start]
        .lines()
        .rev()
        .take(8)
        .chain(text[line_start..].lines().skip(1).take(8))
    {
        let prefix = leading(line);
        if line.trim().is_empty() {
            continue;
        }
        if prefix.contains('\t') {
            return "\t".into();
        }
        let n = prefix.len();
        if n == 0 || n > 8 {
            continue;
        }
        width = if width == 0 { n } else { gcd(width, n) };
    }
    if width == 0 {
        if lang == "go" {
            return "\t".into();
        }
        width = if matches!(
            lang,
            "javascript"
                | "jsx"
                | "typescript"
                | "tsx"
                | "angular-ts"
                | "ruby"
                | "json"
                | "jsonc"
                | "json5"
                | "css"
                | "scss"
                | "less"
        ) {
            2
        } else {
            4
        };
    }
    " ".repeat(width)
}
fn gcd(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

#[cfg(test)]
#[path = "indent_tests.rs"]
mod tests;
