use super::*;

#[test]
#[ignore = "opens the native consent dialog on a disposable Windows desktop"]
fn windows_consent_defaults_to_no() {
    use std::{
        thread,
        time::{Duration, Instant},
    };
    use winsafe::{AccelMenuCtrl, HWND, co::DLGID};
    // This test can dismiss only the dialog belonging to this test process.
    let observer = thread::spawn(|| {
        let deadline = Instant::now() + Duration::from_secs(8);
        while Instant::now() < deadline {
            if let Ok(Some(window)) = HWND::FindWindow(None, Some("Code: One permissions"))
                && window.GetWindowThreadProcessId().1 == std::process::id()
                && window.IsWindowVisible()
                && let Ok(no) = window.GetDlgItem(DLGID::NO.raw())
            {
                let focused = winsafe::GetGUIThreadInfo(window.GetWindowThreadProcessId().0)
                    .ok()
                    .is_some_and(|info| info.hwndFocus == no);
                if focused || Instant::now() + Duration::from_millis(100) >= deadline {
                    window.SendCommand(AccelMenuCtrl::Menu(DLGID::NO.raw()));
                    return focused;
                }
            }
            thread::sleep(Duration::from_millis(20));
        }
        false
    });
    assert!(!confirm("Disposable dialog test").unwrap());
    assert!(observer.join().unwrap());
}

#[test]
fn windows_command_requires_one_native_review() {
    use code_one_backend::projects;
    use serde_json::json;
    let profile = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let store = Store::open(profile.path()).unwrap();
    assert!(
        store
            .review(json!({"task":"qa","action":"tools.arm"}), false)
            .is_err()
    );
    let mut db = store.0.lock().unwrap();
    db.execute(
        "INSERT INTO task(id,title) VALUES('qa','Disposable command')",
        [],
    )
    .unwrap();
    let project = projects::create(&db, "Disposable").unwrap();
    projects::grant_selected(&db, &project, folder.path()).unwrap();
    projects::bind_task(&db, "qa", Some(&project)).unwrap();
    assert!(
        store
            .5
            .set_mode(&mut db, "qa", Mode::BuildUnrestricted)
            .is_err()
    );
    store
        .5
        .enable_after_native_confirmation(&mut db, "qa")
        .unwrap();
    db.execute(
        "INSERT INTO agent_run(id,task_id,state) VALUES('run','qa','running')",
        [],
    )
    .unwrap();
    store.5.context_for_run(&db, "qa", "run").unwrap();
    let cmd =
        std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32/cmd.exe");
    let request = json!({"code_one_proposal":{"tool":"run_command","root":0,"args":[cmd,"/d","/c","echo","code-one-qa"]}});
    let review = store
        .5
        .propose(&mut db, "qa", "run", &request.to_string())
        .unwrap()
        .unwrap();
    db.execute(
        "UPDATE agent_run SET state='awaiting_approval' WHERE id='run'",
        [],
    )
    .unwrap();
    assert!(
        store
            .5
            .begin(&mut db, "qa", &review.id, true, false)
            .is_err()
    );
    let approved = store
        .5
        .begin(&mut db, "qa", &review.id, true, true)
        .unwrap()
        .unwrap();
    let result = approved.execute();
    assert!(result.ok, "{}", result.output);
    assert_eq!(
        result.output["stdout"].as_str().unwrap().trim(),
        "code-one-qa"
    );
    tools::finish(&db, &result).unwrap();
    assert!(
        store
            .5
            .begin(&mut db, "qa", &review.id, true, true)
            .is_err()
    );
}
