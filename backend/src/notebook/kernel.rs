use super::{CellResult, invalid, server::Server};
use crate::workspace::Workspace;
use serde::Serialize;
use serde_json::{Value, json};
use std::io;
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tungstenite::{Message, WebSocket, client::IntoClientRequest};
use uuid::Uuid;

#[derive(Clone)]
pub struct Kernel {
    pub name: String,
    server: Arc<Server>,
    running: Arc<Mutex<()>>,
}
#[derive(Debug, Serialize)]
pub struct Completion {
    pub matches: Vec<String>,
    pub start: usize,
    pub end: usize,
}

impl Kernel {
    pub fn available() -> bool {
        #[cfg(unix)]
        use std::os::unix::fs::PermissionsExt;
        let command =
            std::env::var_os("CODE_ONE_JUPYTER_LAB").unwrap_or_else(|| "jupyter-lab".into());
        let file = std::path::Path::new(&command);
        let executable = |p: &std::path::Path| {
            #[cfg(unix)]
            {
                p.metadata()
                    .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            }
            #[cfg(windows)]
            {
                let executable = if p.extension().is_none() {
                    p.with_extension("exe")
                } else {
                    p.to_owned()
                };
                executable
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                    && executable.is_file()
            }
        };
        if file.components().count() > 1 {
            return executable(file);
        }
        std::env::var_os("PATH")
            .is_some_and(|paths| std::env::split_paths(&paths).any(|p| executable(&p.join(file))))
    }
    pub fn busy(&self) -> bool {
        self.running.try_lock().is_err()
    }

    pub fn launch(workspace: &Workspace, root: usize, path: &str, name: &str) -> io::Result<Self> {
        let server = Self::start_server(workspace, root, path, Some(name))?;
        Ok(Self {
            name: name.to_owned(),
            server: Arc::new(server),
            running: Arc::new(Mutex::new(())),
        })
    }
    pub fn installed(
        workspace: &Workspace,
        root: usize,
        path: &str,
        current: Option<&Kernel>,
    ) -> io::Result<Vec<Value>> {
        if let Some(kernel) = current {
            return kernel.server.specs();
        }
        Self::start_server(workspace, root, path, None)?.specs()
    }
    fn start_server(
        workspace: &Workspace,
        root: usize,
        path: &str,
        name: Option<&str>,
    ) -> io::Result<Server> {
        let (_pin, cwd) = workspace.tool_directory(root, path)?;
        let filename = path
            .rsplit('/')
            .next()
            .filter(|p| p.to_ascii_lowercase().ends_with(".ipynb"))
            .ok_or_else(|| invalid("Choose a notebook"))?;
        let command =
            std::env::var_os("CODE_ONE_JUPYTER_LAB").unwrap_or_else(|| "jupyter-lab".into());
        Server::launch(&command, &cwd, filename, name)
    }

    /// Contains a short-lived bearer credential. Open in the local browser only.
    pub fn lab_url(&self) -> String {
        self.server.lab_url()
    }
    pub fn interrupt(&self) -> io::Result<()> {
        self.server.action("interrupt")
    }
    pub fn restart(&self) -> io::Result<()> {
        self.server.action("restart")
    }

    pub fn complete(&self, source: &str, position: usize) -> io::Result<Completion> {
        let _busy = self
            .running
            .try_lock()
            .map_err(|_| io::Error::other("Kernel is busy"))?;
        let mut channels = self.connect()?;
        let id = channels.send(
            "complete_request",
            json!({"code":source,"cursor_pos":position}),
        )?;
        let deadline = Instant::now() + Duration::from_secs(12);
        loop {
            let msg = channels.receive(&id, deadline)?;
            if msg["header"]["msg_type"] == "complete_reply" {
                let c = &msg["content"];
                return Ok(Completion {
                    matches: serde_json::from_value(c["matches"].clone())?,
                    start: c["cursor_start"].as_u64().unwrap_or(0) as usize,
                    end: c["cursor_end"].as_u64().unwrap_or(0) as usize,
                });
            }
        }
    }

    pub(super) fn execute(&self, cells: &[(usize, String)]) -> io::Result<Vec<CellResult>> {
        let _busy = self
            .running
            .try_lock()
            .map_err(|_| io::Error::other("Kernel is busy"))?;
        if cells.is_empty() {
            return Ok(Vec::new());
        }
        let mut channel = self.connect()?;
        let mut results = Vec::new();
        for (index, source) in cells {
            let id = channel.send(
                "execute_request",
                json!({"code":source,"silent":false,"store_history":true,
                "user_expressions":{},"allow_stdin":false,"stop_on_error":true}),
            )?;
            let result = match channel.result(*index, &id) {
                Ok(result) => result,
                Err(error) => {
                    let _ = self.interrupt();
                    return Err(error);
                }
            };
            let ok = result.success;
            results.push(result);
            if !ok {
                break;
            }
        }
        Ok(results)
    }

    fn connect(&self) -> io::Result<Channels> {
        let session = Uuid::new_v4().to_string();
        let address = format!(
            "ws://127.0.0.1:{}/api/kernels/{}/channels?session_id={session}",
            self.server.port, self.server.kernel
        );
        let mut req = address.into_client_request().map_err(io::Error::other)?;
        req.headers_mut().insert(
            "Authorization",
            self.server.auth().parse().map_err(io::Error::other)?,
        );
        let sock = TcpStream::connect(("127.0.0.1", self.server.port))?;
        // Jupyter waits for a cold or restarted kernel to answer kernel_info
        // before upgrading the connection. Message polling starts afterwards.
        sock.set_read_timeout(Some(Duration::from_secs(35)))?;
        sock.set_write_timeout(Some(Duration::from_secs(8)))?;
        let (ws, _) = tungstenite::client(req, sock).map_err(|e| match e {
            tungstenite::HandshakeError::Failure(tungstenite::Error::Http(response)) => {
                io::Error::other(format!(
                    "Jupyter rejected the kernel channel ({})",
                    response.status()
                ))
            }
            tungstenite::HandshakeError::Failure(tungstenite::Error::Io(error)) => error,
            _ => io::Error::other("Jupyter kernel channel handshake did not finish"),
        })?;
        ws.get_ref()
            .set_read_timeout(Some(Duration::from_secs(1)))?;
        Ok(Channels { ws, session })
    }
}

struct Channels {
    ws: WebSocket<TcpStream>,
    session: String,
}

impl Channels {
    fn send(&mut self, kind: &str, content: Value) -> io::Result<String> {
        let id = Uuid::new_v4().to_string();
        let msg = json!({"header":{"msg_id":id,"username":"code-one","session":self.session,"msg_type":kind,"version":"5.3"},
            "parent_header":{},"metadata":{},"content":content,"channel":"shell","buffers":[]});
        self.ws
            .send(Message::Text(msg.to_string().into()))
            .map_err(io::Error::other)?;
        Ok(id)
    }

    fn receive(&mut self, id: &str, deadline: Instant) -> io::Result<Value> {
        while Instant::now() < deadline {
            match self.ws.read() {
                Ok(Message::Text(data)) => {
                    let msg: Value = serde_json::from_str(&data)?;
                    if msg["parent_header"]["msg_id"] == id {
                        return Ok(msg);
                    }
                }
                Ok(Message::Close(_)) => {
                    return Err(io::Error::other("Jupyter closed the kernel channel"));
                }
                Err(tungstenite::Error::Io(e))
                    if matches!(
                        e.kind(),
                        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                    ) =>
                {
                    continue;
                }
                Err(e) => return Err(io::Error::other(e)),
                _ => (),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "The kernel did not reply in time",
        ))
    }

    fn result(&mut self, index: usize, id: &str) -> io::Result<CellResult> {
        let deadline = Instant::now() + Duration::from_secs(60 * 60);
        let mut r = CellResult {
            index,
            execution_count: None,
            outputs: vec![],
            success: true,
        };
        let (mut idle, mut reply, mut bytes, mut clear) = (false, false, 0usize, false);
        while !idle || !reply {
            let msg = self.receive(id, deadline)?;
            let kind = msg["header"]["msg_type"].as_str().unwrap_or_default();
            let mut c = msg["content"].clone();
            match kind {
                "status" if c["execution_state"] == "idle" => idle = true,
                "execute_reply" => {
                    reply = true;
                    r.success = c["status"] == "ok";
                    r.execution_count = c["execution_count"].as_i64();
                }
                "clear_output" => {
                    clear = c["wait"] == true;
                    if !clear {
                        r.outputs.clear();
                        bytes = 0;
                    }
                }
                "stream" | "display_data" | "execute_result" | "error" => {
                    if clear {
                        r.outputs.clear();
                        bytes = 0;
                        clear = false;
                    }
                    if let Some(o) = c.as_object_mut() {
                        o.remove("transient");
                    }
                    c["output_type"] = json!(kind);
                    bytes += c.to_string().len();
                    if bytes > 8 << 20 {
                        return Err(invalid(
                            "Cell output exceeds 8 MiB; open the notebook in JupyterLab",
                        ));
                    }
                    r.outputs.push(c);
                }
                _ => (),
            }
        }
        Ok(r)
    }
}
