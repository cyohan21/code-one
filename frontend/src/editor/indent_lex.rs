//! Small, bounded lexical scan for indentation; never parses the whole document on typing.
pub(super) struct Context {
    pub code: String,
    pub opens: Vec<(u8, usize)>,
    pub literal: bool,
}

pub(super) fn context(text: &str, at: usize, lang: &str) -> Context {
    let mut start = at.saturating_sub(65_536);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    // A bounded lookbehind keeps typing responsive even in very large files.
    if start > 0 {
        start = text[start..at].find('\n').map_or(at, |n| start + n + 1);
    }
    let bytes = text.as_bytes();
    let hash = matches!(
        lang,
        "python" | "gdscript" | "ruby" | "zsh" | "bash" | "sh" | "powershell" | "php"
    );
    let slash = !matches!(
        lang,
        "python" | "gdscript" | "ruby" | "lua" | "zsh" | "bash" | "sh"
    );
    let mut out = Context {
        code: String::new(),
        opens: Vec::new(),
        literal: false,
    };
    let (mut i, mut quote, mut triple, mut block, mut comment) = (start, 0, false, 0usize, false);
    while i < at {
        let c = bytes[i];
        let next = bytes.get(i + 1).copied().unwrap_or(0);
        if c == b'\n' {
            out.code.clear();
            comment = false;
            if !triple && quote != b'`' {
                quote = 0;
            }
            i += 1;
            continue;
        }
        if comment {
            i += 1;
            continue;
        }
        if block > 0 {
            if c == b'/' && next == b'*' {
                block += 1;
                i += 2;
            } else if c == b'*' && next == b'/' {
                block -= 1;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if quote != 0 {
            if c == b'\\' {
                i = (i + 2).min(at);
                continue;
            }
            let width = if triple { 3 } else { 1 };
            if c == quote && (width == 1 || bytes[i..at].starts_with(&[quote; 3])) {
                i += width;
                quote = 0;
                triple = false;
            } else {
                i += 1;
            }
            continue;
        }
        if (hash && c == b'#')
            || (slash && c == b'/' && next == b'/')
            || (lang == "lua" && c == b'-' && next == b'-')
        {
            comment = true;
            i += 1;
            continue;
        }
        if slash && c == b'/' && next == b'*' {
            block = 1;
            i += 2;
            continue;
        }
        // A Rust lifetime such as 'a is not a character literal.
        let apostrophe =
            c == b'\'' && (lang != "rust" || bytes.get(i + 2) == Some(&b'\'') || next == b'\\');
        if c == b'"' || apostrophe || c == b'`' {
            quote = c;
            triple = matches!(lang, "python" | "gdscript") && bytes[i..at].starts_with(&[c, c, c]);
            out.code.push('x'); // Keep a literal from exposing a preceding block opener.
            i += if triple { 3 } else { 1 };
            continue;
        }
        if matches!(c, b'{' | b'[' | b'(') {
            out.opens.push((c, i));
        }
        if let Some(open) = opener(c)
            && out.opens.last().is_some_and(|(ch, _)| *ch == open)
        {
            out.opens.pop();
        }
        out.code.push(if c.is_ascii() { c as char } else { 'x' });
        i += 1;
    }
    out.literal = quote != 0 || block > 0;
    out
}

pub(super) fn opener(c: u8) -> Option<u8> {
    match c {
        b'}' => Some(b'{'),
        b']' => Some(b'['),
        b')' => Some(b'('),
        _ => None,
    }
}
