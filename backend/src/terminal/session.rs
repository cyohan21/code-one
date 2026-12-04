use super::poison;
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde_json::{Value, json};
use std::{
    io::{self, Read, Write},
    num::NonZeroU16,
    path::Path,
    sync::{Arc, Mutex, Weak},
    thread,
    time::Duration,
};

struct Screen {
    parser: vt100::Parser,
    revision: u64,
    exited: bool,
    exit_code: Option<u32>,
}
pub(super) struct Session {
    pub workspace: String,
    life: Weak<()>,
    master: Mutex<Box<dyn MasterPty + Send>>,
    input: Mutex<Box<dyn Write + Send>>,
    child: Mutex<Box<dyn Child + Send + Sync>>,
    screen: Arc<Mutex<Screen>>,
}

impl Session {
    pub fn start(
        workspace: &str,
        cwd: &Path,
        rows: u16,
        cols: u16,
        life: Weak<()>,
    ) -> io::Result<Arc<Self>> {
        let pair = native_pty_system()
            .openpty(dimensions(rows, cols))
            .map_err(io::Error::other)?;
        let mut reader = pair.master.try_clone_reader().map_err(io::Error::other)?;
        let writer = pair.master.take_writer().map_err(io::Error::other)?;
        #[cfg(unix)]
        let mut cmd = {
            let mut shell =
                CommandBuilder::new(std::env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into()));
            shell.arg("-i");
            shell
        };
        #[cfg(windows)]
        let mut cmd =
            CommandBuilder::new(std::env::var_os("COMSPEC").unwrap_or_else(|| "cmd.exe".into()));
        cmd.cwd(cwd);
        cmd.env("TERM", "xterm-256color");
        let child = pair.slave.spawn_command(cmd).map_err(io::Error::other)?;
        drop(pair.slave);
        let screen = Arc::new(Mutex::new(Screen {
            parser: vt100::Parser::new(nz(rows), nz(cols), 1500),
            revision: 1,
            exited: false,
            exit_code: None,
        }));
        let session = Arc::new(Self {
            workspace: workspace.into(),
            life,
            master: Mutex::new(pair.master),
            input: Mutex::new(writer),
            child: Mutex::new(child),
            screen: screen.clone(),
        });
        thread::Builder::new()
            .name("terminal-output".into())
            .spawn(move || {
                let mut buf = [0u8; 8192];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            let Ok(mut s) = screen.lock() else { break };
                            s.parser.process(&buf[..n]);
                            s.revision += 1;
                        }
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }
            })?;
        let weak = Arc::downgrade(&session);
        thread::Builder::new()
            .name("terminal-lifetime".into())
            .spawn(move || {
                while let Some(s) = weak.upgrade() {
                    if !s.valid() {
                        s.terminate();
                        return;
                    }
                    let status = s
                        .child
                        .lock()
                        .ok()
                        .and_then(|mut c| c.try_wait().ok())
                        .flatten();
                    if let Some(status) = status {
                        if let Ok(mut state) = s.screen.lock() {
                            state.exited = true;
                            state.exit_code = Some(status.exit_code());
                            state.revision += 1;
                        }
                        return;
                    }
                    drop(s);
                    thread::sleep(Duration::from_millis(150));
                }
            })?;
        Ok(session)
    }
    pub fn valid(&self) -> bool {
        self.life.strong_count() > 0
    }
    pub fn write(&self, b: &[u8]) -> io::Result<()> {
        let mut w = self.input.lock().map_err(poison)?;
        w.write_all(b)?;
        w.flush()
    }
    pub fn resize(&self, rows: u16, cols: u16) -> io::Result<()> {
        self.master
            .lock()
            .map_err(poison)?
            .resize(dimensions(rows, cols))
            .map_err(io::Error::other)?;
        let mut s = self.screen.lock().map_err(poison)?;
        s.parser.set_size(nz(rows), nz(cols));
        s.revision += 1;
        Ok(())
    }
    pub fn snapshot(&self, after: Option<u64>, scroll: usize, buffer: bool) -> io::Result<Value> {
        let mut s = self.screen.lock().map_err(poison)?;
        if after == Some(s.revision) && scroll == s.parser.screen().scrollback() {
            return Ok(Value::Null);
        }
        let text = if buffer {
            // Collect the bounded scrollback in screen-sized chunks, oldest first.
            // A continuous buffer keeps selection offsets stable while the UI scrolls.
            let screen = s.parser.screen_mut();
            let (rows, cols) = screen.size();
            let mut offset = screen.scrollback_len();
            let mut lines = Vec::with_capacity(offset + rows.get() as usize);
            while offset > 0 {
                screen.set_scrollback(offset);
                lines.extend(
                    screen
                        .rows(0, cols.get())
                        .take(offset.min(rows.get() as usize)),
                );
                offset = offset.saturating_sub(rows.get() as usize);
            }
            screen.set_scrollback(0);
            lines.extend(screen.rows(0, cols.get()));
            lines.join("\n")
        } else {
            s.parser.screen_mut().set_scrollback(scroll);
            let screen = s.parser.screen();
            screen
                .rows(0, screen.size().1.get())
                .collect::<Vec<_>>()
                .join("\n")
        };
        let screen = s.parser.screen();
        let (rows, cols) = screen.size();
        Ok(
            json!({"text":text,"revision":s.revision,"exited":s.exited,"exitCode":s.exit_code,
            "cursor":screen.cursor_position(),"cursorHidden":screen.hide_cursor(),"bracketedPaste":screen.bracketed_paste(),"rows":rows.get(),"cols":cols.get(),"scroll":screen.scrollback(),"history":screen.scrollback_len()}),
        )
    }
    pub fn terminate(&self) {
        if let Ok(mut c) = self.child.lock() {
            if c.try_wait().ok().flatten().is_some() {
                return;
            }
            #[cfg(unix)]
            if let Ok(master) = self.master.lock()
                && let Some(group) = master
                    .process_group_leader()
                    .and_then(rustix::process::Pid::from_raw)
            {
                let _ = rustix::process::kill_process_group(group, rustix::process::Signal::HUP);
            }
            let _ = c.kill();
            let _ = c.wait();
        }
        if let Ok(mut s) = self.screen.lock() {
            s.exited = true;
            s.revision += 1;
        }
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.terminate();
    }
}
fn dimensions(rows: u16, cols: u16) -> PtySize {
    PtySize {
        rows,
        cols,
        pixel_height: 0,
        pixel_width: 0,
    }
}
fn nz(n: u16) -> NonZeroU16 {
    NonZeroU16::new(n).expect("validated terminal size")
}
