use super::{Notebook, invalid};
use crate::workspace::Workspace;
use base64::{Engine, engine::general_purpose::STANDARD};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd, html};
use serde_json::Value;
use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

impl Notebook {
    /// Export the current working copy beside the source. Repeated exports keep
    /// existing files and claim the next free filename atomically.
    pub fn export(
        &self,
        workspace: &Workspace,
        root: usize,
        path: &str,
        format: &str,
    ) -> io::Result<String> {
        let (stem, _) = path
            .rsplit_once('.')
            .filter(|(_, ext)| ext.eq_ignore_ascii_case("ipynb"))
            .ok_or_else(|| invalid("Choose a notebook"))?;
        let (ext, bytes) = match format {
            "html" => ("html", self.html()?.into_bytes()),
            "pdf" => ("pdf", pdf(&self.html()?)?),
            "python" => ("py", self.python()?),
            _ => return Err(invalid("Choose Python, HTML, or PDF")),
        };
        for n in 1..=1000 {
            let target = if n == 1 {
                format!("{stem}.{ext}")
            } else {
                format!("{stem} ({n}).{ext}")
            };
            match workspace.create(root, &target, &bytes) {
                Ok(()) => return Ok(target),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "Choose another notebook name before exporting again",
        ))
    }

    fn html(&self) -> io::Result<String> {
        let mut out = String::from(
            r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data:"><title>Notebook</title><style>body{max-width:56rem;margin:3rem auto;padding:0 1.6rem;color:#202428;font:16px/1.5 system-ui}section{margin:1.4rem 0}pre{white-space:pre-wrap;overflow-wrap:anywhere;font:14px/1.5 monospace}.code{background:#f2f4f6;border-radius:6px;padding:.8rem}img{max-width:100%}table{border-collapse:collapse}td,th{padding:.3rem;border:1px solid #aeb6be}@media print{body{margin:0}img{break-inside:avoid}}</style></head><body>"#,
        );
        for (i, cell) in self.document["cells"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
        {
            out.push_str("<section>");
            let source = self.source(i)?;
            if cell["cell_type"] == "markdown" {
                // Keep inline formatting and readable link/attachment labels. Never
                // import raw HTML, remote resources, or active notebook MIME data.
                let parser =
                    Parser::new_ext(&source, Options::ENABLE_TABLES).filter_map(|ev| match ev {
                        Event::Html(v) | Event::InlineHtml(v) => Some(Event::Text(v)),
                        Event::Start(Tag::Link { .. } | Tag::Image { .. })
                        | Event::End(TagEnd::Link | TagEnd::Image) => None,
                        other => Some(other),
                    });
                html::push_html(&mut out, parser);
            } else {
                out.push_str("<pre class=\"code\">");
                escape(&mut out, &source);
                out.push_str("</pre>");
            }
            for output in cell["outputs"].as_array().into_iter().flatten() {
                if let Some((mime, pic)) = image(&output["data"]) {
                    out.push_str("<img alt=\"Cell output\" src=\"data:");
                    out.push_str(mime);
                    out.push_str(";base64,");
                    out.push_str(&pic);
                    out.push_str("\">");
                } else {
                    let text = match output["output_type"].as_str() {
                        Some("stream") => multiline(&output["text"]),
                        Some("error") => output["traceback"]
                            .as_array()
                            .map(|rows| {
                                rows.iter()
                                    .filter_map(Value::as_str)
                                    .collect::<Vec<_>>()
                                    .join("\n")
                            })
                            .unwrap_or_default(),
                        _ => multiline(&output["data"]["text/plain"]),
                    };
                    if !text.is_empty() {
                        out.push_str("<pre>");
                        escape(&mut out, &text);
                        out.push_str("</pre>");
                    }
                }
            }
            out.push_str("</section>");
        }
        out.push_str("</body></html>");
        Ok(out)
    }

    fn python(&self) -> io::Result<Vec<u8>> {
        let meta = &self.document["metadata"];
        if let Some(lang) = meta["language_info"]["name"]
            .as_str()
            .or(meta["kernelspec"]["language"].as_str())
            && !lang.eq_ignore_ascii_case("python")
        {
            return Err(invalid("Python export requires a Python notebook"));
        }
        let tmp = tempfile::tempdir()?;
        let mut doc = self.document.clone();
        for cell in doc["cells"].as_array_mut().unwrap() {
            if cell["cell_type"] == "code" {
                cell["outputs"] = serde_json::json!([]);
            }
        }
        let input = tmp.path().join("source.ipynb");
        fs::write(&input, serde_json::to_vec(&doc)?)?;
        let binary = std::env::var_os("CODE_ONE_JUPYTER_NBCONVERT")
            .or_else(|| {
                std::env::var_os("CODE_ONE_JUPYTER_LAB").and_then(|p| {
                    let parent = PathBuf::from(p);
                    let tool = parent.parent()?.join("jupyter-nbconvert");
                    tool.is_file().then(|| tool.into_os_string())
                })
            })
            .unwrap_or_else(|| OsString::from("jupyter-nbconvert"));
        let output = tmp.path().join("source.py");
        let mut cmd = Command::new(binary);
        cmd.current_dir(tmp.path())
            .args(["--to", "python", "--stdout", "source.ipynb"])
            .env("JUPYTER_CONFIG_DIR", tmp.path())
            .stdin(Stdio::null())
            .stdout(fs::File::create(&output)?)
            .stderr(Stdio::null());
        run(
            &mut cmd,
            "Install nbconvert alongside JupyterLab to export Python",
        )?;
        fs::read(output)
    }
}

fn multiline(v: &Value) -> String {
    v.as_str()
        .map(str::to_string)
        .or_else(|| {
            v.as_array()?
                .iter()
                .map(Value::as_str)
                .collect::<Option<String>>()
        })
        .unwrap_or_default()
}
fn escape(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
}
fn image(data: &Value) -> Option<(&'static str, String)> {
    for (mime, signature) in [
        ("image/png", b"\x89PNG\r\n\x1a\n".as_slice()),
        ("image/jpeg", b"\xff\xd8\xff".as_slice()),
    ] {
        let encoded = multiline(&data[mime]);
        if encoded.is_empty() || encoded.len() > 12 << 20 {
            continue;
        }
        let encoded = encoded.trim().replace(['\r', '\n'], "");
        if STANDARD
            .decode(&encoded)
            .is_ok_and(|b| b.starts_with(signature))
        {
            return Some((mime, encoded));
        }
    }
    None
}
fn pdf(html: &str) -> io::Result<Vec<u8>> {
    let tmp = tempfile::tempdir()?;
    let input = tmp.path().join("notebook.html");
    let output = tmp.path().join("notebook.pdf");
    fs::write(&input, html)?;
    let binaries = [
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
        "/usr/bin/chromium",
        "/usr/bin/google-chrome",
    ];
    let bin = std::env::var_os("CODE_ONE_CHROMIUM")
        .or_else(|| {
            binaries
                .iter()
                .find(|p| Path::new(p).is_file())
                .map(OsString::from)
        })
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "Install Chromium or set CODE_ONE_CHROMIUM to export PDF",
            )
        })?;
    let mut cmd = Command::new(bin);
    cmd.current_dir(tmp.path())
        .args([
            "--headless=new",
            "--disable-gpu",
            "--disable-background-networking",
            "--disable-component-update",
            "--disable-extensions",
            "--disable-sync",
            "--no-first-run",
            "--no-pdf-header-footer",
        ])
        .arg(format!(
            "--user-data-dir={}",
            tmp.path().join("profile").display()
        ))
        .arg(format!("--print-to-pdf={}", output.display()))
        .arg(
            url::Url::from_file_path(input)
                .map_err(|_| invalid("Invalid export path"))?
                .as_str(),
        )
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    run(&mut cmd, "Chromium could not print the notebook")?;
    let file = fs::read(output)?;
    if !file.starts_with(b"%PDF-") {
        return Err(io::Error::other("Chromium returned an invalid PDF"));
    }
    Ok(file)
}
fn run(cmd: &mut Command, why: &str) -> io::Result<()> {
    let mut child = cmd
        .spawn()
        .map_err(|e| io::Error::new(e.kind(), format!("{why}: {e}")))?;
    let deadline = Instant::now() + Duration::from_secs(40);
    loop {
        if let Some(exit) = child.try_wait()? {
            return if exit.success() {
                Ok(())
            } else {
                Err(io::Error::other(why.to_owned()))
            };
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::new(io::ErrorKind::TimedOut, why.to_owned()));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}
