use crate::{Workspace, settings::Page, shell::button};
use rune::{Color, El, Span, col};

const COMMANDS: &[(&str, Page)] = &[
    ("/automation", Page::Automations),
    ("/skills", Page::Skills),
    ("/projects", Page::Projects),
    ("/usage", Page::Usage),
    ("/settings", Page::General),
    ("/archive", Page::Archive),
];
pub fn execute(s: &mut Workspace) -> bool {
    if let Some((_, page)) = COMMANDS
        .iter()
        .find(|(cmd, _)| *cmd == s.composer.text.trim())
    {
        s.composer.clear();
        s.open_settings(*page);
        return true;
    }
    false
}
pub fn spans(s: &Workspace) -> Vec<Span> {
    let mut spans = Vec::new();
    let text = &s.composer.text;
    for (start, word) in tokens(text) {
        let color = if word.starts_with("${")
            && word.ends_with('}')
            && s.skill_names.iter().any(|n| n == &word[2..word.len() - 1])
        {
            Color::p3(0.92, 0.73, 0.30)
        } else if COMMANDS.iter().any(|(name, _)| *name == word) {
            Color::p3(0.48, 0.74, 1.)
        } else {
            continue;
        };
        spans.push(Span {
            start: start as u32,
            end: (start + word.len()) as u32,
            color: Some(color),
            ..Default::default()
        });
    }
    spans
}
fn tokens(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.split_whitespace()
        .map(move |w| (w.as_ptr() as usize - text.as_ptr() as usize, w))
}
pub fn popup(s: &Workspace) -> Option<El> {
    let cursor = s.composer.focus;
    let before = s.composer.text.get(..cursor)?;
    let token = before.rsplit(char::is_whitespace).next()?;
    let start = cursor - token.len();
    let options: Vec<String> = if let Some(query) = token.strip_prefix('$') {
        if query.ends_with('}') {
            return None;
        }
        let query = query.trim_start_matches('{').to_lowercase();
        s.skill_names
            .iter()
            .filter(|n| n.to_lowercase().contains(&query))
            .take(10)
            .map(|n| format!("${{{n}}}"))
            .collect()
    } else if token.starts_with('/') {
        COMMANDS
            .iter()
            .filter(|(n, _)| n.starts_with(token))
            .map(|(n, _)| n.to_string())
            .collect()
    } else {
        return None;
    };
    if options.is_empty() {
        return None;
    }
    let mut results = col().gap(3.);
    for choice in options {
        results = results.child(button(&choice, &format!("suggest-{choice}")).on_press(
            move |s: &mut Workspace| {
                if cursor <= s.composer.text.len()
                    && s.composer.text.is_char_boundary(start)
                    && s.composer.text.is_char_boundary(cursor)
                {
                    s.composer.anchor = start;
                    s.composer.focus = cursor;
                    s.composer.insert(&format!("{choice} "));
                }
            },
        ));
    }
    Some(results)
}
