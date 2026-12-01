//! Import top-level Markdown speaker labels while leaving message bodies in source form.
use super::{Connection, Failure, Reply, db_error, invalid, params};
use code_one_protocol::tasks::MAX_MARKDOWN_IMPORT;
use pulldown_cmark::{Event, HeadingLevel, Parser, Tag};
use regex::Regex;
use std::{path::Path, sync::LazyLock};

type Turn<'a> = (&'static str, &'a str);

fn transcript<'a>(name: &str, source: &'a str) -> Result<(String, Vec<Turn<'a>>), Failure> {
    static SPEAKER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?ix)^
            (?:\*\*|__)?
            (?P<role>user|human|you|assistant|ai|agent|cursor|copilot|github\x20copilot|
                claude(?:\x20code)?|codex|chatgpt|gemini|cline|roo(?:\x20code)?|windsurf|cascade)
            (?:[\t\x20]+\([^()\r\n]*\))?
            (?:(?:\*\*|__)? : (?:\*\*|__)? [\t\x20]* | (?:\*\*|__)? [\t\x20]* $)",
        )
        .expect("valid speaker label pattern")
    });
    let source = source.trim_start_matches('\u{feff}');
    if source.len() > MAX_MARKDOWN_IMPORT || source.contains('\0') || source.trim().is_empty() {
        return Err(invalid(
            "Choose a nonempty UTF-8 Markdown file up to 8 MiB.",
        ));
    }
    let mut title = None;
    let mut depth = 0usize;
    let mut role = "user";
    let mut start = 0;
    let mut found = false;
    let mut turns = Vec::new();
    let mut push = |role, body: &'a str| -> Result<(), Failure> {
        let body = body.trim_matches(['\r', '\n']);
        if !body.trim().is_empty() {
            if turns.len() == 10_000 {
                return Err(invalid("This transcript exceeds 10,000 messages."));
            }
            turns.push((role, body));
        }
        Ok(())
    };
    for (event, span) in Parser::new(source).into_offset_iter() {
        let tag = match event {
            Event::Start(tag) => {
                depth += 1;
                tag
            }
            Event::End(_) => {
                depth -= 1;
                continue;
            }
            _ => continue,
        };
        let heading = matches!(tag, Tag::Heading { .. });
        if depth != 1 || !(heading || matches!(tag, Tag::Paragraph)) {
            continue;
        }
        let mut offset = span.start;
        for raw in source[span.clone()].split_inclusive('\n') {
            let line = raw.trim_end_matches(['\n', '\r']);
            let content = if heading {
                line.trim_start_matches('#').trim()
            } else {
                line
            };
            let next = offset + raw.len();
            if let Some(c) = SPEAKER.captures(content)
                && (heading
                    || content.starts_with("**")
                    || content.starts_with("__")
                    || c[0].contains(':'))
            {
                push(role, &source[start..offset])?;
                found = true;
                role = if ["user", "human", "you"]
                    .iter()
                    .any(|r| c["role"].eq_ignore_ascii_case(r))
                {
                    "user"
                } else {
                    "assistant"
                };
                let rest = &content[c.get(0).unwrap().end()..];
                start = if rest.is_empty() {
                    next
                } else {
                    offset + line.find(content).unwrap_or(0) + c.get(0).unwrap().end()
                };
            } else if matches!(
                tag,
                Tag::Heading {
                    level: HeadingLevel::H1,
                    ..
                }
            ) && !found
                && title.is_none()
                && source[..offset].trim().is_empty()
                && !content.is_empty()
            {
                title = Some(content.trim_end_matches(" #").trim());
                start = next;
            }
            offset = next;
            if heading {
                break;
            }
        }
    }
    if found {
        push(role, &source[start..])?;
    } else {
        push("user", source)?;
    }
    if turns.is_empty() {
        return Err(invalid("This transcript has no message text."));
    }
    let fallback = Path::new(name)
        .file_stem()
        .and_then(|v| v.to_str())
        .unwrap_or("");
    let title = title.unwrap_or(fallback).trim();
    let title = if title.is_empty() {
        "Imported conversation"
    } else {
        title
    };
    Ok((title.chars().take(100).collect(), turns))
}

pub(super) fn save(
    db: &mut Connection,
    id: &str,
    name: &str,
    markdown: &str,
    project: Option<&str>,
) -> Result<Reply, Failure> {
    if uuid::Uuid::parse_str(id).is_err() {
        return Err(invalid("Invalid session ID"));
    }
    let (title, turns) = transcript(name, markdown)?;
    let tx = db.transaction().map_err(db_error)?;
    tx.execute(
        "INSERT INTO task(id,title) VALUES(?1,?2)",
        params![id, title],
    )
    .map_err(db_error)?;
    code_one_backend::projects::bind_task(&tx, id, project).map_err(|e| invalid(&e))?;
    {
        let mut insert = tx
            .prepare("INSERT INTO message(task_id,role,body) VALUES(?1,?2,?3)")
            .map_err(db_error)?;
        for (role, text) in turns {
            // A foreign transcript can quote Code: One's internal attachment syntax.
            let literal = if role == "user" && !code_one_protocol::images::split(text).1.is_empty()
            {
                format!(" {text}")
            } else {
                text.to_owned()
            };
            insert
                .execute(params![id, role, literal])
                .map_err(db_error)?;
        }
    }
    tx.commit().map_err(db_error)?;
    Ok(Reply::Saved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_and_copilot_styles_preserve_literal_markdown() {
        let raw = "\u{feff}# Investigate rendering\r\n\r\n**User**\r\nExplain this.\r\n\r\n**Cursor**\r\n\r\n~~~markdown\r\n## User\r\nAssistant: example\r\n~~~\r\n\r\n> User: quoted\r\n\r\nUser: Again?\r\nGitHub Copilot: Yes.";
        let (title, turns) = transcript("export.md", raw).unwrap();
        assert_eq!(title, "Investigate rendering");
        assert_eq!(
            turns,
            [
                ("user", "Explain this."),
                (
                    "assistant",
                    "~~~markdown\r\n## User\r\nAssistant: example\r\n~~~\r\n\r\n> User: quoted"
                ),
                ("user", "Again?"),
                ("assistant", "Yes.")
            ]
        );
    }

    #[test]
    fn opencode_headings_and_plain_text_fallback() {
        let (_, turns) = transcript("chat.md", "## User\nHi\n\n## Assistant (Build · model)\n    indented code\n\n**You:** More\n**Claude Code**: Sure").unwrap();
        assert_eq!(
            turns,
            [
                ("user", "Hi"),
                ("assistant", "    indented code"),
                ("user", "More"),
                ("assistant", "Sure")
            ]
        );
        let text = "# Notes\n\n- A list\n- **User:** an example";
        assert_eq!(
            transcript("chat.md", text).unwrap(),
            ("Notes".into(), vec![("user", text)])
        );
        assert_eq!(
            transcript("Résumé.markdown", "Some notes").unwrap().0,
            "Résumé"
        );
        assert!(transcript("empty.md", "## User\n## Assistant\n").is_err());
        assert!(transcript("binary.md", "x\0y").is_err());
    }

    #[test]
    fn import_creates_only_history_and_rolls_back_an_invalid_project() {
        let home = tempfile::tempdir().unwrap();
        let store = super::super::Store::open(home.path()).unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        let import = |project| code_one_protocol::tasks::Command::ImportMarkdown {
            id: id.clone(),
            name: "topic.md".into(),
            markdown: "User: Hello\nAssistant: Hi".into(),
            project,
        };
        assert!(
            store
                .run_from(import(Some("missing".into())), false)
                .is_err()
        );
        assert!(matches!(
            store.run_from(import(None), false),
            Ok(Reply::Saved)
        ));
        assert!(store.run_from(import(None), false).is_err());
        let result = store
            .run_from(code_one_protocol::tasks::Command::Open { id }, false)
            .unwrap();
        let Reply::Conversation(c) = result else {
            panic!("expected conversation")
        };
        assert!(!c.task.parked && c.latest_run.is_none() && c.last_user.is_some());
        assert_eq!(c.messages.len(), 2);
        assert_eq!(c.messages[1].text, "Hi");
        assert_eq!(c.task.title, "topic");
    }
}
