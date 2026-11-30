//! nbformat 4 documents. Only explicitly requested code cells run.
mod export;
mod kernel;
mod server;
use crate::workspace::{SaveResult, Workspace};
pub use kernel::{Completion, Kernel};
use serde::Serialize;
use serde_json::{Value, json};
use std::io;

#[derive(Debug, Serialize)]
pub struct Notebook {
    pub document: Value,
    pub revision: String,
}

#[derive(Debug, Serialize)]
pub struct CellResult {
    pub index: usize,
    pub execution_count: Option<i64>,
    pub outputs: Vec<Value>,
    pub success: bool,
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

impl Notebook {
    pub fn open(workspace: &Workspace, root: usize, path: &str) -> io::Result<Self> {
        let file = workspace.read(root, path)?;
        Self::parse(&file.text, file.revision)
    }

    pub fn parse(text: &str, revision: String) -> io::Result<Self> {
        let document: Value = serde_json::from_str(text)?;
        if document["nbformat"] != 4 || !document["cells"].is_array() {
            return Err(invalid("Choose an nbformat 4 notebook"));
        }
        Ok(Self { document, revision })
    }

    pub fn source(&self, index: usize) -> io::Result<String> {
        let source = &self.cell(index)?["source"];
        if let Some(text) = source.as_str() {
            return Ok(text.into());
        }
        source
            .as_array()
            .and_then(|lines| lines.iter().map(Value::as_str).collect::<Option<String>>())
            .ok_or_else(|| invalid("Invalid notebook cell source"))
    }

    fn cell(&self, index: usize) -> io::Result<&Value> {
        self.document["cells"]
            .get(index)
            .filter(|v| v.is_object())
            .ok_or_else(|| invalid("Unknown notebook cell"))
    }

    pub fn edit(&mut self, index: usize, source: &str) -> io::Result<()> {
        self.cell(index)?;
        self.document["cells"][index]["source"] = json!(source);
        Ok(())
    }

    pub fn apply(&mut self, result: CellResult) -> io::Result<()> {
        if self.cell(result.index)?["cell_type"] != "code" {
            return Err(invalid("Choose a code cell"));
        }
        let cell = &mut self.document["cells"][result.index];
        cell["outputs"] = Value::Array(result.outputs);
        cell["execution_count"] = json!(result.execution_count);
        Ok(())
    }

    pub fn save(
        &mut self,
        workspace: &Workspace,
        root: usize,
        path: &str,
    ) -> io::Result<SaveResult> {
        let mut text = serde_json::to_string_pretty(&self.document)?;
        text.push('\n');
        let result = workspace.save(root, path, &self.revision, &text)?;
        if let SaveResult::Saved { revision } = &result {
            self.revision.clone_from(revision);
        }
        Ok(result)
    }

    pub fn run(&self, kernel: &Kernel, index: Option<usize>) -> io::Result<Vec<CellResult>> {
        let indices: Vec<_> = match index {
            Some(i) => {
                if self.cell(i)?["cell_type"] != "code" {
                    return Err(invalid("Choose a code cell"));
                }
                vec![i]
            }
            None => self.document["cells"]
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
                .filter_map(|(i, c)| (c["cell_type"] == "code").then_some(i))
                .collect(),
        };
        let sources = indices
            .into_iter()
            .map(|i| Ok((i, self.source(i)?)))
            .collect::<io::Result<Vec<_>>>()?;
        kernel.execute(&sources)
    }
}
