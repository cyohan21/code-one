use super::{MAX_DRAFT, Suggestions, Workspace, context};
use code_one_protocol::{
    mentions::{self, Action, Found, Lines, Request, Scope},
    tasks::Command,
};
use rune::Tx;
use std::time::Duration;

#[derive(Default)]
pub(crate) struct FileMentions {
    search: Option<(Scope, String)>,
    due: Option<f64>,
    next: u64,
    files: Vec<Found>,
    pub(super) limited: bool,
    reading: Option<Selection>,
    ready: bool,
    deferred: Option<(String, usize, String)>,
}
struct Selection {
    ticket: u64,
    session: String,
    start: usize,
    token: String,
}
fn scope(s: &Workspace) -> Option<Scope> {
    let project = s
        .current
        .as_ref()
        .map_or_else(|| s.projects.selected(), |c| c.task.project.clone());
    let editor = s.editor.grant().map(|(id, n)| (id.to_owned(), n));
    (project.is_some() || editor.is_some()).then(|| Scope {
        project,
        editor,
        task: s.current.as_ref().map(|c| c.task.id.clone()),
    })
}
fn token(s: &Workspace) -> Option<(usize, &str)> {
    if s.navigation.is_some()
        || s.settings.is_some()
        || s.composer.is_composing()
        || s.composer.focus != s.composer.anchor
    {
        return None;
    }
    let before = s.composer.text.get(..s.composer.focus)?;
    let word = before.rsplit(char::is_whitespace).next()?;
    word.strip_prefix('@')
        .map(|t| (before.len() - word.len(), t))
}
fn search(s: &Workspace) -> Option<(Scope, String)> {
    let (_, token) = token(s)?;
    let (query, _) = mentions::query(token);
    if query.len() > 1024 {
        return None;
    }
    Some((scope(s)?, query.to_string()))
}
pub(crate) fn tick(s: &mut Workspace, tx: &mut Tx) {
    let query = search(s);
    if s.file_mentions.search != query {
        let m = &mut s.file_mentions;
        m.search = query;
        m.next = m.next.wrapping_add(1);
        m.files.clear();
        m.ready = false;
        m.limited = false;
        m.due = m.search.as_ref().map(|_| s.now + 0.12);
    }
    let m = &mut s.file_mentions;
    if let Some(due) = m.due {
        if s.now < due {
            tx.wake_after(Duration::from_secs_f64(due - s.now));
            return;
        }
        m.due = None;
        if let Some((scope, query)) = &m.search {
            let request = Request {
                ticket: m.next,
                scope: scope.clone(),
                action: Action::Search {
                    query: query.clone(),
                },
            };
            s.send_command(Command::FileMention { request }, false);
        }
    }
}

fn names(s: &Workspace, range: Option<Lines>) -> Vec<(String, &Found)> {
    let suffix = range.map_or_else(String::new, Lines::suffix);
    let files = &s.file_mentions.files;
    files
        .iter()
        .take(10)
        .enumerate()
        .map(|(i, f)| {
            let mut label = format!("@{}{suffix}", f.path);
            if files
                .iter()
                .any(|o| o.path == f.path && o.folder != f.folder)
            {
                label.push_str(&format!(" · {} ({})", f.name, i + 1));
            }
            (label, f)
        })
        .collect()
}

pub(super) fn options(s: &Workspace, word: &str) -> Vec<String> {
    let Some(key) = search(s) else { return vec![] };
    if s.file_mentions.search.as_ref() != Some(&key) {
        return vec![];
    }
    names(s, mentions::query(word).1)
        .into_iter()
        .map(|(label, _)| label)
        .collect()
}

pub(super) fn choose(s: &mut Workspace, label: &str, start: usize) {
    let Some((_, raw)) = token(s) else { return };
    let raw = raw.to_owned();
    let lines = mentions::query(&raw).1;
    let Some((_, f)) = names(s, lines).into_iter().find(|(name, _)| name == label) else {
        return;
    };
    let action = Action::Read {
        folder: f.folder.clone(),
        path: f.path.clone(),
        lines,
        prefer_buffer: f
            .buffer
            .as_deref()
            .and_then(|path| s.editor.context_text(path))
            .is_some(),
    };
    let Some(scope) = scope(s) else { return };
    let session = s.compose_id();
    let m = &mut s.file_mentions;
    m.next = m.next.wrapping_add(1);
    let request = Request {
        ticket: m.next,
        scope,
        action,
    };
    m.reading = Some(Selection {
        ticket: m.next,
        session,
        start,
        token: raw,
    });
    s.send_command(Command::FileMention { request }, false);
}
// A fast Return/Tab can arrive before the debounced search. Bind that choice
// to its original caret and conversation, just like an asynchronous file read.
pub(super) fn choose_when_ready(s: &mut Workspace) -> bool {
    let Some(key) = search(s) else {
        return false;
    };
    let Some((start, word)) = token(s) else {
        return false;
    };
    let full_word = format!("@{word}");
    if s.composer_options.dismissed.as_ref() == Some(&(start, full_word)) {
        return false;
    }
    if s.file_mentions.ready && s.file_mentions.search.as_ref() == Some(&key) {
        return false;
    }
    let word = word.to_owned();
    let session = s.compose_id();
    s.file_mentions.deferred = Some((session, start, word));
    true
}
pub(crate) fn pending(s: &Workspace) -> bool {
    s.file_mentions
        .reading
        .as_ref()
        .is_some_and(|r| token(s) == Some((r.start, r.token.as_str())))
}

pub(crate) fn receive(
    s: &mut Workspace,
    request: &Request,
    result: std::result::Result<mentions::Result, String>,
) {
    if let Action::Search { query } = &request.action {
        if request.ticket != s.file_mentions.next
            || s.file_mentions.search.as_ref() != Some(&(request.scope.clone(), query.clone()))
        {
            return;
        }
        s.file_mentions.ready = true;
        match result {
            Ok(mentions::Result::Search { files, limited }) => {
                s.file_mentions.limited = limited || files.len() > 10;
                s.file_mentions.files = files;
            }
            Err(error) => s.status = error.into(),
            _ => {}
        }
        if let Some((session, start, word)) = s.file_mentions.deferred.take()
            && token(s) == Some((start, word.as_str()))
            && s.compose_id() == session
            && let Some(label) = options(s, &word).into_iter().next()
        {
            choose(s, &label, start);
        }
        return;
    }
    if !s
        .file_mentions
        .reading
        .as_ref()
        .is_some_and(|r| r.ticket == request.ticket)
    {
        return;
    }
    let selected = s.file_mentions.reading.take().expect("matched request");
    if s.compose_id() != selected.session
        || token(s) != Some((selected.start, selected.token.as_str()))
        || !scope(s).is_some_and(|sc| {
            sc.project == request.scope.project && sc.editor == request.scope.editor
        })
    {
        return;
    }
    let Action::Read { path, lines, .. } = &request.action else {
        return;
    };
    let insert = (|| -> std::result::Result<String, String> {
        let mentions::Result::Read { buffer, text } = result? else {
            return Err("Unexpected file response.".into());
        };
        let bytes = if let Some(local) = buffer
            .as_deref()
            .and_then(|path| s.editor.context_text(path))
        {
            if let Some(range) = lines {
                range.extract(local)?
            } else {
                local
            }
        } else {
            text.as_deref()
                .ok_or("The open file closed. Select it again.")?
        };
        let name = format!("{path}{}", lines.map_or_else(String::new, Lines::suffix));
        let block = context::block(&name, bytes)?;
        if s.wire().len() - (s.composer.focus - selected.start) + block.len() > MAX_DRAFT {
            return Err("The file and prompt exceed the 1.25 MiB draft limit.".into());
        }
        Ok(block)
    })();
    match insert {
        Ok(block) => {
            s.composer.set_selection(selected.start, s.composer.focus);
            s.composer.insert(&block);
            s.composer_options = Suggestions::default();
        }
        Err(error) => s.status = error.into(),
    }
}
