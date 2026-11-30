use code_one_protocol::{Connection, HELLO, Hello, VERSION};
use std::{
    error::Error,
    fs,
    process::{Command, Stdio},
    thread,
    time::Duration,
};

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

fn hello() -> Result<Hello> {
    let file = fs::File::open(code_one_protocol::profile()?.join("connection.json"))?;
    let connection: Connection = serde_json::from_reader(file)?;
    let response = ureq::get(format!("{}{HELLO}", connection.origin()))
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

pub fn connect() -> Result<String> {
    let handshake = match hello() {
        Ok(found) => found,
        Err(_) => {
            let mut exe = std::env::current_exe()?;
            exe.set_file_name(format!("code-one-backend{}", std::env::consts::EXE_SUFFIX));
            let mut process = Command::new(exe)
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
    Ok(handshake.instance)
}
