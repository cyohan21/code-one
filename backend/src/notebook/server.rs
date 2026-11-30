use super::invalid;
use serde_json::{Value, json};
use std::ffi::OsStr;
use std::io;
use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use tempfile::TempDir;
use uuid::Uuid;

pub(super) struct Server {
    pub(super) port: u16,
    token: String,
    child: Child,
    _runtime: TempDir,
    agent: ureq::Agent,
    pub(super) kernel: String,
    name: String,
}

impl Server {
    pub(super) fn launch(
        command: &OsStr,
        cwd: &Path,
        filename: &str,
        kernel: Option<&str>,
    ) -> io::Result<Self> {
        let port = TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port();
        let runtime = tempfile::tempdir()?;
        let token = Uuid::new_v4().simple().to_string();
        let root = runtime.path();
        let child = Command::new(command).current_dir(cwd)
            .args(["--no-browser", "--ServerApp.ip=127.0.0.1", "--ServerApp.port_retries=0", "--ServerApp.root_dir=.",
                "--ServerApp.open_browser=False", "--ServerApp.allow_remote_access=False"])
            .arg(format!("--ServerApp.port={port}"))
            .env("JUPYTER_TOKEN",&token).env("JUPYTER_CONFIG_DIR",root.join("config"))
            .env("JUPYTER_DATA_DIR",root.join("data")).env("JUPYTER_RUNTIME_DIR",root.join("run"))
            .env("IPYTHONDIR",root.join("ipython"))
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
            .map_err(|e| io::Error::new(e.kind(), format!("Could not start JupyterLab. Install jupyterlab and a kernel, or set CODE_ONE_JUPYTER_LAB: {e}")))?;
        let agent = ureq::Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(15)))
            .build()
            .into();
        let mut server = Self {
            port,
            token,
            child,
            _runtime: runtime,
            agent,
            kernel: String::new(),
            name: filename.into(),
        };
        let deadline = Instant::now() + Duration::from_secs(35);
        let info = root_info(&server._runtime, server.child.id());
        loop {
            if server.child.try_wait()?.is_some() {
                return Err(io::Error::other("JupyterLab exited during startup"));
            }
            // The launched process must publish its own runtime file before any credentials are sent.
            if std::fs::read(&info)
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                .is_some_and(|v| {
                    v["port"].as_u64() == Some(port as u64) && v["token"] == server.token
                })
            {
                break;
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "JupyterLab did not become ready",
                ));
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        let Some(kernel) = kernel else {
            return Ok(server);
        };
        let session = server.post(
            "api/sessions",
            json!({"path":filename,"name":filename,"type":"notebook","kernel":{"name":kernel}}),
        )?;
        let id = session["kernel"]["id"]
            .as_str()
            .ok_or_else(|| invalid("Jupyter did not return a kernel ID"))?;
        server.kernel = Uuid::parse_str(id).map_err(io::Error::other)?.to_string();
        Ok(server)
    }

    pub(super) fn specs(&self) -> io::Result<Vec<Value>> {
        let reply: Value = self
            .agent
            .get(format!("http://127.0.0.1:{}/api/kernelspecs", self.port))
            .header("Authorization", self.auth())
            .call()
            .map_err(io::Error::other)?
            .body_mut()
            .with_config()
            .limit(2 << 20)
            .read_json()
            .map_err(io::Error::other)?;
        let catalog = reply["kernelspecs"]
            .as_object()
            .ok_or_else(|| invalid("Jupyter returned an invalid kernel catalog"))?;
        Ok(catalog.iter().filter_map(|(name, entry)| {
            let spec = entry["spec"].as_object()?;
            Some(json!({"name":name,"display_name":spec.get("display_name").and_then(Value::as_str).unwrap_or(name),
                "language":spec.get("language").and_then(Value::as_str).unwrap_or("")}))
        }).collect())
    }

    pub(super) fn auth(&self) -> String {
        format!("token {}", self.token)
    }
    pub(super) fn post(&self, route: &str, body: Value) -> io::Result<Value> {
        let url = format!("http://127.0.0.1:{}/{route}", self.port);
        let mut res = self
            .agent
            .post(&url)
            .header("Authorization", self.auth())
            .send_json(body)
            .map_err(io::Error::other)?;
        if res.status().as_u16() == 204 {
            return Ok(Value::Null);
        }
        let bytes = res
            .body_mut()
            .with_config()
            .limit(2 << 20)
            .read_to_vec()
            .map_err(io::Error::other)?;
        if bytes.is_empty() {
            Ok(Value::Null)
        } else {
            Ok(serde_json::from_slice(&bytes)?)
        }
    }
    pub(super) fn action(&self, name: &str) -> io::Result<()> {
        self.post(&format!("api/kernels/{}/{name}", self.kernel), json!({}))
            .map(|_| ())
    }
    pub(super) fn lab_url(&self) -> String {
        let mut url =
            url::Url::parse(&format!("http://127.0.0.1:{}", self.port)).expect("loopback URL");
        url.path_segments_mut()
            .unwrap()
            .extend(["lab", "tree", self.name.as_str()]);
        url.query_pairs_mut().append_pair("token", &self.token);
        url.into()
    }
}

fn root_info(runtime: &TempDir, pid: u32) -> std::path::PathBuf {
    runtime
        .path()
        .join("run")
        .join(format!("jpserver-{pid}.json"))
}

impl Drop for Server {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_some() {
            return;
        }
        if !self.kernel.is_empty() {
            let _ = self.post("api/shutdown", json!({}));
            for _ in 0..40 {
                if self.child.try_wait().ok().flatten().is_some() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
