use code_one_protocol::{Connection, HELLO, Hello, VERSION};
use std::{
    error::Error,
    fs,
    process::{Command, Stdio},
    thread,
    time::Duration,
};

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

fn client() -> &'static ureq::Agent {
    static CLIENT: std::sync::LazyLock<ureq::Agent> = std::sync::LazyLock::new(|| {
        ureq::Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(45)))
            .build()
            .new_agent()
    });
    &CLIENT
}

fn hello() -> Result<Hello> {
    let file = fs::File::open(code_one_protocol::profile()?.join("connection.json"))?;
    let connection: Connection = serde_json::from_reader(file)?;
    let response = client()
        .get(format!("{}{HELLO}", connection.origin()))
        .config()
        .timeout_global(Some(Duration::from_secs(2)))
        .max_redirects(0)
        .build()
        .header("Authorization", format!("Bearer {}", connection.token))
        .call()?
        .body_mut()
        .read_json()?;
    Ok(response)
}

type InitialView = Result<code_one_protocol::tasks::Reply>;
static STARTUP: std::sync::Mutex<Option<thread::JoinHandle<InitialView>>> =
    std::sync::Mutex::new(None);

fn load_initial_view() -> InitialView {
    connect()?;
    command(&code_one_protocol::tasks::Command::Bootstrap)
}

/// Read the initial workspace while the OS creates the native window.
pub fn prefetch() {
    *STARTUP.lock().expect("startup lock") = Some(thread::spawn(load_initial_view));
}

pub fn attach(sender: std::sync::mpsc::Sender<crate::Event>, wake: rune::Waker) {
    let initial = STARTUP.lock().expect("startup lock").take();
    let ready = initial
        .as_ref()
        .is_some_and(thread::JoinHandle::is_finished);
    let deliver = move || {
        let reply = match initial {
            Some(worker) => worker
                .join()
                .unwrap_or_else(|_| Err("Could not load the initial workspace".into())),
            None => load_initial_view(),
        };
        let _ = sender.send(crate::Event::Connected(
            reply.map(Some).map_err(|e| e.to_string()),
        ));
        wake();
    };
    if ready {
        deliver();
    } else {
        thread::spawn(deliver);
    }
}

fn connect() -> Result<String> {
    let handshake = match hello() {
        Ok(found) => found,
        Err(_) => {
            let mut exe = std::env::current_exe()?;
            exe.set_file_name(format!("code-one-backend{}", std::env::consts::EXE_SUFFIX));
            let mut service = Command::new(exe);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                service.creation_flags(0x0800_0000); // CREATE_NO_WINDOW for the background service.
            }
            let mut process = service
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?;
            let mut connected = None;
            for _ in 0..40 {
                if let Ok(found) = hello() {
                    connected = Some(found);
                    break;
                }
                thread::sleep(Duration::from_millis(50));
            }
            thread::spawn(move || {
                let _ = process.wait();
            });
            connected.ok_or("The local service did not become ready")?
        }
    };
    if handshake.version != VERSION {
        return Err("Incompatible backend version. Restart Code: One after updating.".into());
    }
    rune::marks::mark("workspace.connected");
    Ok(handshake.instance)
}

pub fn command(cmd: &code_one_protocol::tasks::Command) -> Result<code_one_protocol::tasks::Reply> {
    let connection: Connection = serde_json::from_reader(fs::File::open(
        code_one_protocol::profile()?.join("connection.json"),
    )?)?;
    let mut response = client()
        .post(format!(
            "{}{}",
            connection.origin(),
            code_one_protocol::tasks::COMMAND
        ))
        .config()
        .http_status_as_error(false)
        .build()
        .header("Authorization", format!("Bearer {}", connection.token))
        .send_json(cmd)?;
    if !response.status().is_success() {
        return Err(response.body_mut().read_to_string()?.into());
    }
    Ok(response
        .body_mut()
        .with_config()
        .limit(128 * 1024 * 1024)
        .read_json()?)
}

pub fn open_preview() -> Result<()> {
    let connection: Connection = serde_json::from_reader(fs::File::open(
        code_one_protocol::profile()?.join("connection.json"),
    )?)?;
    client()
        .head(format!("{}/index.html", connection.origin()))
        .call()
        .map_err(|_| "Browser assets unavailable. Build the web preview and reopen it.")?;
    let mut exe = std::env::current_exe()?;
    exe.set_file_name(format!("code-one-backend{}", std::env::consts::EXE_SUFFIX));
    let status = Command::new(exe)
        .arg("--open")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err("Could not open the local preview".into())
    }
}

pub(crate) fn open_trace_file(path: &std::path::Path) -> std::io::Result<()> {
    let dir = code_one_protocol::profile()?
        .join("activity")
        .canonicalize()?;
    let path = path.canonicalize()?;
    if path.parent() != Some(dir.as_path())
        || path.extension().is_none_or(|ext| ext != "log")
        || !path.is_file()
    {
        return Err(std::io::Error::other("The session log is unavailable."));
    }
    #[cfg(target_os = "macos")]
    let mut viewer = {
        let mut cmd = Command::new("/usr/bin/open");
        cmd.arg("-t");
        cmd
    };
    #[cfg(target_os = "windows")]
    let mut viewer = Command::new("notepad.exe");
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut viewer = Command::new("xdg-open");
    let mut child = viewer.arg(path).spawn()?;
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
