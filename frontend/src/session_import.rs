use crate::{Event, Workspace};
use code_one_protocol::tasks::{Command, MAX_MARKDOWN_IMPORT};
use rune::{FileDialogOptions, Tx};

pub(super) fn pick(s: &mut Workspace, tx: &mut Tx) {
    if s.importing || !s.connected {
        return;
    }
    let (Some(sender), Some(wake)) = (s.sender.clone(), s.wake.clone()) else {
        return;
    };
    let project = s.projects.selected();
    s.importing = true;
    tx.pick_file(
        FileDialogOptions {
            title: "Import Markdown conversation".into(),
            ..Default::default()
        }
        .filter("Markdown", &["md", "markdown", "mdown"]),
        move |s: &mut Workspace, picked, _| {
            let file = match picked {
                Ok(Some(file)) => file,
                Ok(None) => {
                    s.importing = false;
                    return;
                }
                Err(e) => {
                    s.importing = false;
                    s.status = e.to_string().into();
                    return;
                }
            };
            let name = file.name().to_owned();
            crate::picked_file::load(file, MAX_MARKDOWN_IMPORT, move |result| {
                let command = result
                    .and_then(|bytes| {
                        String::from_utf8(bytes)
                            .map_err(|_| "Choose a UTF-8 Markdown file.".to_owned())
                    })
                    .map(|markdown| Command::ImportMarkdown {
                        id: uuid::Uuid::new_v4().to_string(),
                        name,
                        markdown,
                        project,
                    });
                let _ = sender.send(Event::MarkdownFile(command));
                wake();
            });
        },
    );
}
