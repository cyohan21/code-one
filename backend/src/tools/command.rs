//! Only reached for an individually approved command after local native confirmation.
//! No shell interpolation. Scoped commands do not spawn external processes.
use super::Result;
#[cfg(not(windows))]
use serde_json::Value;
#[cfg(not(windows))]
use std::path::Path;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(super) use windows::run;

#[cfg(not(any(unix, windows)))]
pub(super) fn run(_: &Path, _: &[String]) -> Result<Value> {
    Err("Unrestricted execution is unavailable on this host".into())
}

#[cfg(unix)]
pub(super) fn run(cwd: &Path, args: &[String]) -> Result<Value> {
    use rustix::{
        fs::{OFlags, fcntl_getfl, fcntl_setfl},
        process::{Pid, Signal, kill_process_group},
    };
    use std::{
        io::{self, Read},
        os::unix::process::CommandExt,
        process::{Command, Stdio},
        time::{Duration, Instant},
    };
    fn drain(reader: &mut impl Read, bytes: &mut Vec<u8>) -> io::Result<()> {
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) => return Ok(()),
                Ok(n) if bytes.len() + n <= 32 * 1024 => bytes.extend_from_slice(&buf[..n]),
                Ok(_) => return Err(io::Error::other("Command exceeded the output limit")),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                Err(e) => return Err(e),
            }
        }
    }
    let mut cmd = Command::new(&args[0]);
    cmd.args(&args[1..])
        .current_dir(cwd)
        .env_clear()
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for key in ["PATH", "HOME", "TMPDIR", "LANG", "LC_ALL"] {
        if let Some(v) = std::env::var_os(key) {
            cmd.env(key, v);
        }
    }
    let mut child = cmd.spawn().map_err(super::e)?;
    let pid = Pid::from_child(&child);
    let mut stdout = child.stdout.take().expect("pipe");
    let mut stderr = child.stderr.take().expect("pipe");
    let result = (|| -> io::Result<Value> {
        fcntl_setfl(&stdout, fcntl_getfl(&stdout)? | OFlags::NONBLOCK)?;
        fcntl_setfl(&stderr, fcntl_getfl(&stderr)? | OFlags::NONBLOCK)?;
        let mut out = vec![];
        let mut err = vec![];
        let start = Instant::now();
        loop {
            drain(&mut stdout, &mut out)?;
            drain(&mut stderr, &mut err)?;
            if let Some(status) = child.try_wait()? {
                drain(&mut stdout, &mut out)?;
                drain(&mut stderr, &mut err)?;
                let stderr = String::from_utf8_lossy(&err);
                if !status.success() {
                    return Err(io::Error::other(format!(
                        "Command exited with {status}. {stderr}"
                    )));
                }
                return Ok(
                    serde_json::json!({"exit_code":status.code(),"stdout":String::from_utf8_lossy(&out),"stderr":stderr}),
                );
            }
            if start.elapsed() > Duration::from_secs(30) {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "Command exceeded 30 seconds",
                ));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    })();
    if result.is_err() && child.try_wait().ok().flatten().is_none() {
        let _ = kill_process_group(pid, Signal::KILL);
        let _ = child.kill();
        let _ = child.wait();
    }
    result.map_err(super::e)
}
