
use super::*;
use std::{env, fs, process::Command, thread};

const HELPER: &str = "tools::command::windows::tests::fixture";
const LEAF: &str = "tools::command::windows::tests::background_fixture";

#[test]
#[ignore = "child of the disposable Windows command runner test"]
fn fixture() -> io::Result<()> {
    let Ok(mode) = fs::read_to_string(".code-one-runner-test") else {
        return Ok(());
    };
    match mode.as_str() {
        "stdout" => println!("ordinary output"),
        "too large" => println!("{}", "x".repeat(OUTPUT_LIMIT + 1)),
        "delay" => thread::sleep(Duration::from_secs(4)),
        "start helper" => {
            let mut child = Command::new(env::current_exe()?)
                .args(["--ignored", "--exact", LEAF])
                .spawn()?;
            let now = Instant::now();
            while !Path::new("helper-started").exists() && now.elapsed() < Duration::from_secs(3) {
                thread::sleep(Duration::from_millis(10));
            }
            assert!(Path::new("helper-started").exists());
            assert!(child.try_wait()?.is_none());
        }
        _ => unreachable!(),
    }
    Ok(())
}

#[test]
#[ignore = "grandchild of the disposable Windows command runner test"]
fn background_fixture() -> io::Result<()> {
    if fs::read_to_string(".code-one-runner-test").as_deref().ok() != Some("start helper") {
        return Ok(());
    }
    fs::write("helper-started", "started")?;
    thread::sleep(Duration::from_secs(1));
    fs::write("helper-finished", "finished")
}

#[test]
fn approved_job_bounds_output_time_and_descendants() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let args = [
        env::current_exe()?.to_string_lossy().into_owned(),
        "--ignored".into(),
        "--exact".into(),
        HELPER.into(),
        "--nocapture".into(),
    ];
    let run = |mode: &str, limit: Duration| {
        fs::write(dir.path().join(".code-one-runner-test"), mode)?;
        execute(dir.path(), &args, limit)
    };
    let normal = run("stdout", TIMEOUT)?;
    assert!(
        normal["stdout"]
            .as_str()
            .unwrap()
            .contains("ordinary output")
    );
    assert_eq!(normal["exit_code"], 0);
    assert!(
        run("too large", TIMEOUT)
            .unwrap_err()
            .to_string()
            .contains("output limit")
    );
    assert_eq!(
        run("delay", Duration::from_millis(300)).unwrap_err().kind(),
        io::ErrorKind::TimedOut
    );
    assert_eq!(run("start helper", TIMEOUT)?["exit_code"], 0);
    thread::sleep(Duration::from_millis(1250));
    assert!(dir.path().join("helper-started").exists());
    assert!(!dir.path().join("helper-finished").exists());
    Ok(())
}
