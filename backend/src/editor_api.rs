//! Human editor requests only. Native grant paths originate in Rune's picker;
//! browser clients use the host picker. The service rejects browser-originated "grant".
use crate::{
    notebook::{Kernel, Notebook},
    workspace::Workspace,
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use uuid::Uuid;

type KernelSlot = Arc<Mutex<Option<Kernel>>>;
#[derive(Default)]
pub struct EditorApi {
    projects: Mutex<HashMap<String, Workspace>>,
    kernels: Mutex<HashMap<(String, usize, String), KernelSlot>>,
}

impl EditorApi {
    pub fn dispatch(&self, request: Value) -> Result<Value, String> {
        let op = field(&request, "op").map_err(|e| e.to_string())?;
        let mut reply = json!({"op":op,"workspace":request["workspace"],"root":request["root"],
            "path":request["path"],"ticket":request["ticket"]});
        match self.perform(op, &request) {
            Ok(value) => reply["value"] = value,
            Err(e) => reply["error"] = json!(e.to_string()),
        }
        Ok(reply)
    }

    fn perform(&self, op: &str, r: &Value) -> io::Result<Value> {
        if op == "grant" || op == "pick" {
            let paths = if op == "pick" {
                let Some(folder) = choose_folder()? else {
                    return Ok(Value::Null);
                };
                vec![folder]
            } else {
                let paths: Vec<PathBuf> = serde_json::from_value(r["roots"].clone())?;
                if paths.is_empty() || paths.len() > 16 {
                    return Err(bad("Choose between one and sixteen folders"));
                }
                paths
            };
            let workspace = Workspace::open(&paths)?;
            let label = paths[0]
                .file_name()
                .unwrap_or(paths[0].as_os_str())
                .to_string_lossy();
            let entries = workspace.list(0, "")?;
            let id = Uuid::new_v4().to_string();
            let mut projects = lock(&self.projects)?;
            if projects.len() >= 64 {
                return Err(bad("Close an existing workspace before opening another"));
            }
            projects.insert(id.clone(), workspace);
            return Ok(
                json!({"id":id,"name":label,"entries":entries,"roots":paths.iter().map(|p| p.file_name().unwrap_or(p.as_os_str()).to_string_lossy()).collect::<Vec<_>>()}),
            );
        }
        let id = field(r, "workspace")?;
        let workspace = lock(&self.projects)?
            .get(id)
            .cloned()
            .ok_or_else(|| bad("Open a folder to grant access"))?;
        if op == "release" {
            lock(&self.projects)?.remove(id);
            // Release Jupyter servers outside the registry lock.
            let mut kernels = lock(&self.kernels)?;
            let keys: Vec<_> = kernels.keys().filter(|k| k.0 == id).cloned().collect();
            let removed: Vec<_> = keys.iter().filter_map(|k| kernels.remove(k)).collect();
            drop(kernels);
            drop(removed);
            return Ok(Value::Null);
        }
        let root = r["root"]
            .as_u64()
            .unwrap_or_default()
            .try_into()
            .map_err(io::Error::other)?;
        let path = field(r, "path")?;
        match op {
            "list" => Ok(json!(workspace.list(root, path)?)),
            "read" => Ok(json!(workspace.read(root, path)?)),
            "save" => Ok(json!(workspace.save(
                root,
                path,
                field(r, "revision")?,
                field(r, "text")?
            )?)),
            "move" => {
                workspace.move_entry(root, path, field(r, "target")?)?;
                Ok(json!({"target":r["target"]}))
            }
            "trash" => {
                workspace.trash(root, path)?;
                Ok(Value::Null)
            }
            "notebook" => Ok(json!(Notebook::open(&workspace, root, path)?)),
            "run" | "complete" | "interrupt" | "restart" | "lab" => {
                let name = r["kernel"].as_str().unwrap_or("python3");
                let key = (id.to_string(), root, path.to_string());
                let slot = {
                    let mut slots = lock(&self.kernels)?;
                    if !slots.contains_key(&key) && slots.len() >= 8 {
                        return Err(bad("Close an existing notebook kernel first"));
                    }
                    slots.entry(key).or_default().clone()
                };
                let kernel = {
                    let mut guard = lock(&slot)?;
                    if guard.is_none() {
                        if matches!(op, "interrupt" | "restart" | "complete") {
                            return Err(bad("Run a notebook cell to start the kernel"));
                        }
                        *guard = Some(Kernel::launch(&workspace, root, path, name)?);
                    }
                    guard.as_ref().unwrap().clone()
                };
                match op {
                    "interrupt" => {
                        kernel.interrupt()?;
                        Ok(Value::Null)
                    }
                    "restart" => {
                        kernel.restart()?;
                        Ok(Value::Null)
                    }
                    "complete" => Ok(json!(
                        kernel.complete(
                            field(r, "source")?,
                            r["position"]
                                .as_u64()
                                .ok_or_else(|| bad("Missing cursor position"))?
                                as usize
                        )?
                    )),
                    "lab" => Ok(json!(kernel.lab_url())),
                    _ => {
                        let book = Notebook::parse(field(r, "text")?, String::new())?;
                        let index = if r["cell"].is_null() {
                            None
                        } else {
                            Some(
                                r["cell"]
                                    .as_u64()
                                    .ok_or_else(|| bad("Unknown notebook cell"))?
                                    as usize,
                            )
                        };
                        Ok(json!(book.run(&kernel, index)?))
                    }
                }
            }
            "shutdown" => {
                let key = (id.to_string(), root, path.to_string());
                let removed = lock(&self.kernels)?.remove(&key);
                drop(removed);
                Ok(Value::Null)
            }
            _ => Err(bad("Unknown editor operation")),
        }
    }
}

fn bad(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, msg)
}
fn field<'a>(v: &'a Value, name: &str) -> io::Result<&'a str> {
    v[name]
        .as_str()
        .ok_or_else(|| bad(&format!("Missing {name}")))
}
fn lock<T>(m: &Mutex<T>) -> io::Result<std::sync::MutexGuard<'_, T>> {
    m.lock()
        .map_err(|_| io::Error::other("Interrupted editor operation"))
}

fn choose_folder() -> io::Result<Option<PathBuf>> {
    #[cfg(target_os = "macos")]
    let (program, args): (&str, &[&str]) = (
        "/usr/bin/osascript",
        &[
            "-e",
            "POSIX path of (choose folder with prompt \"Open a folder in Code: One\")",
        ],
    );
    #[cfg(target_os = "linux")]
    let (program, args): (&str, &[&str]) = (
        "/usr/bin/zenity",
        &[
            "--file-selection",
            "--directory",
            "--title=Open a folder in Code: One",
        ],
    );
    let out = std::process::Command::new(program)
        .args(args)
        .output()
        .map_err(|e| {
            io::Error::new(
                e.kind(),
                "The host folder picker is unavailable. Use the native desktop app.",
            )
        })?;
    if !out.status.success() {
        if String::from_utf8_lossy(&out.stderr).contains("(-128)")
            || (cfg!(target_os = "linux") && out.status.code() == Some(1))
        {
            return Ok(None);
        }
        return Err(io::Error::other("The host folder picker could not open"));
    }
    let raw = String::from_utf8(out.stdout).map_err(io::Error::other)?;
    Ok(Some(PathBuf::from(raw.strip_suffix('\n').unwrap_or(&raw))))
}
