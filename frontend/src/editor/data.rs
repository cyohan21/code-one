//! Page structured files while keeping their complete, original text as the editable source.
use super::{
    Workspace,
    view::{button, small},
};
use rune::{El, ScrollSpec, col, row, text};
use serde_json::Value;

const PAGE: usize = 32;
const COLUMNS: usize = 4;
const MAX_PREVIEW: usize = 4 * 1024 * 1024;

pub(super) enum Preview {
    Table {
        delim: u8,
        starts: Vec<csv::Position>,
        page: usize,
        count: usize,
        column: usize,
    },
    Json {
        tree: Value,
        path: Vec<String>,
        page: usize,
    },
    Unavailable(String),
}

pub(super) fn supports(path: &str) -> bool {
    matches!(
        path.rsplit('.')
            .next()
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("json" | "csv" | "tsv")
    )
}
impl Preview {
    pub fn new(path: &str, source: &str) -> Self {
        if source.len() > MAX_PREVIEW {
            return Self::Unavailable("Structured previews support files up to 4 MiB. Open Source to edit the complete file.".into());
        }
        if path.to_ascii_lowercase().ends_with(".json") {
            return match serde_json::from_str(source) {
                Ok(tree) => Self::Json {
                    tree,
                    path: vec![],
                    page: 0,
                },
                Err(e) => Self::Unavailable(format!("JSON preview unavailable: {e}")),
            };
        }
        let delim = if path.to_ascii_lowercase().ends_with(".tsv") {
            b'\t'
        } else {
            b','
        };
        let mut starts = vec![];
        let mut count: usize = 0;
        let mut parser = reader(source, delim);
        let mut record = csv::StringRecord::new();
        loop {
            let pos = parser.position().clone();
            match parser.read_record(&mut record) {
                Ok(true) => {
                    if count.is_multiple_of(PAGE) {
                        starts.push(pos);
                    }
                    count += 1;
                }
                Ok(false) => break,
                Err(e) => return Self::Unavailable(format!("Table preview unavailable: {e}")),
            }
        }
        Self::Table {
            delim,
            starts,
            page: 0,
            count,
            column: 0,
        }
    }
    pub fn view(&self, file: &str, source: &str) -> El {
        let mut out = col()
            .grow(1.)
            .min_h(0.)
            .w_full()
            .padding(12.)
            .gap(5.)
            .scroll(ScrollSpec::default());
        match self {
            Self::Unavailable(message) => out.child(small(message)),
            Self::Table {
                delim,
                starts,
                page,
                count,
                column,
            } => {
                let Some(pos) = starts.get(*page) else {
                    return out.child(small("Empty table"));
                };
                let mut r = reader(source, *delim);
                if let Err(err) = r.seek(pos.clone()) {
                    return out.child(small(&err.to_string()));
                }
                let mut record = csv::StringRecord::new();
                let mut width = 0;
                let mut body = col().w_full().gap(1.);
                for i in 0..PAGE {
                    if !matches!(r.read_record(&mut record), Ok(true)) {
                        break;
                    }
                    width = width.max(record.len());
                    let mut line = row()
                        .w_full()
                        .gap(5.)
                        .center_y()
                        .padding(4.)
                        .child(small(&(page * PAGE + i + 1).to_string()).w(42.));
                    for j in *column..column + COLUMNS {
                        let entry = record.get(j).unwrap_or("");
                        line = line.child(text(short(entry)).grow(1.).min_w(0.).truncate());
                    }
                    body = body.child(line);
                }
                out = out.child(paging(file, *page, *count));
                let mut nav = row().gap(5.).w_full().center_y().child(
                    small(&format!(
                        "Columns {}–{}",
                        column + 1,
                        (column + COLUMNS).min(width).max(column + 1)
                    ))
                    .grow(1.),
                );
                if *column > 0 {
                    nav = nav.child(action(
                        file,
                        "Earlier columns",
                        "data-left",
                        Action::Columns(false),
                    ));
                }
                if column + COLUMNS < width {
                    nav = nav.child(action(
                        file,
                        "More columns",
                        "data-right",
                        Action::Columns(true),
                    ));
                }
                out.child(nav).child(body)
            }
            Self::Json { tree, path, page } => {
                let Some(value) = select(tree, path) else {
                    return out.child(small("Open Source to view this value."));
                };
                if !path.is_empty() {
                    out = out.child(
                        row()
                            .gap(5.)
                            .child(action(file, "Up", "data-up", Action::Parent))
                            .child(small(&path.join(" / ")).truncate()),
                    );
                }
                let offset = page * PAGE;
                match value {
                    Value::Object(map) => {
                        out = out.child(paging(file, *page, map.len()));
                        for (key, value) in map.iter().skip(offset).take(PAGE) {
                            out = out.child(item(file, key, value));
                        }
                    }
                    Value::Array(list) => {
                        out = out.child(paging(file, *page, list.len()));
                        for (i, value) in list.iter().enumerate().skip(offset).take(PAGE) {
                            out = out.child(item(file, &i.to_string(), value));
                        }
                    }
                    _ => out = out.child(text(short(&value.to_string())).wrap()),
                }
                out
            }
        }
    }
}
fn reader(source: &str, delim: u8) -> csv::Reader<std::io::Cursor<&[u8]>> {
    csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(delim)
        .from_reader(std::io::Cursor::new(source.as_bytes()))
}
fn select<'a>(mut tree: &'a Value, path: &[String]) -> Option<&'a Value> {
    for key in path {
        tree = if tree.is_array() {
            tree.get(key.parse::<usize>().ok()?)?
        } else {
            tree.get(key)?
        };
    }
    Some(tree)
}
fn short(s: &str) -> String {
    let mut chars = s.chars();
    let mut out = chars.by_ref().take(160).collect::<String>();
    if chars.next().is_some() {
        out.push('…');
    }
    out
}
fn item(file: &str, key: &str, value: &Value) -> El {
    let group = match value {
        Value::Object(v) => Some(format!("{} fields", v.len())),
        Value::Array(v) => Some(format!("{} items", v.len())),
        _ => None,
    };
    let line = row()
        .w_full()
        .padding(4.)
        .gap(8.)
        .center_y()
        .child(small(&short(key)).grow(1.).min_w(0.).truncate());
    if let Some(group) = group {
        line.child(action(
            file,
            &group,
            &format!("data-open/{key}"),
            Action::Child(key.into()),
        ))
    } else {
        line.child(
            text(short(&value.to_string()))
                .grow(2.)
                .min_w(0.)
                .truncate(),
        )
    }
}
#[derive(Clone)]
enum Action {
    Page(usize),
    Columns(bool),
    Child(String),
    Parent,
}
fn action(file: &str, label: &str, key: &str, action: Action) -> El {
    let file = file.to_owned();
    button(label, key).on_press(move |s: &mut Workspace| {
        let Some(view) = s.editor.files.get_mut(&file).and_then(|b| b.data.as_mut()) else {
            return;
        };
        match (view, &action) {
            (Preview::Json { page, .. } | Preview::Table { page, .. }, Action::Page(n)) => {
                *page = *n
            }
            (Preview::Table { column, .. }, Action::Columns(right)) => {
                *column = if *right {
                    *column + COLUMNS
                } else {
                    column.saturating_sub(COLUMNS)
                }
            }
            (Preview::Json { path, page, .. }, Action::Child(key)) => {
                path.push(key.clone());
                *page = 0;
            }
            (Preview::Json { path, page, .. }, Action::Parent) => {
                path.pop();
                *page = 0;
            }
            _ => {}
        }
    })
}
fn paging(file: &str, page: usize, total: usize) -> El {
    let mut line = row().gap(5.).w_full().center_y().child(
        small(&format!(
            "{}–{} of {total}",
            usize::from(total > 0) + page * PAGE,
            ((page + 1) * PAGE).min(total)
        ))
        .grow(1.),
    );
    if page > 0 {
        line = line.child(action(
            file,
            "Previous",
            "data-previous",
            Action::Page(page - 1),
        ));
    }
    if (page + 1) * PAGE < total {
        line = line.child(action(file, "Next", "data-next", Action::Page(page + 1)));
    }
    line
}
