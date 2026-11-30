use super::*;
use std::os::windows::fs::OpenOptionsExt as _;
use winx::file::ShareMode;

#[test]
fn replaces_only_the_selected_revision() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let grant = Workspace::open(&[dir.path().to_owned()])?;
    let doc = dir.path().join("draft.txt");
    std::fs::write(&doc, "initial")?;
    let other = dir.path().join("linked.txt");
    std::fs::hard_link(&doc, &other)?;
    let opened = grant.read(0, "draft.txt")?;
    assert!(matches!(
        grant.save(0, "draft.txt", &opened.revision, "new text")?,
        SaveResult::Saved { .. }
    ));
    assert_eq!(std::fs::read_to_string(&doc)?, "new text");
    let conflict = grant.save(0, "draft.txt", &opened.revision, "stale work")?;
    assert!(matches!(conflict, SaveResult::Conflict { current } if current.text == "new text"));
    assert_eq!(std::fs::read_to_string(&doc)?, "new text");
    assert_eq!(std::fs::read_to_string(&other)?, "initial");
    assert_eq!(grant.list(0, "")?.len(), 2);
    // A separate writer holding the file prevents replacement while it is open.
    let locked = std::fs::OpenOptions::new()
        .write(true)
        .share_mode(ShareMode::all().bits())
        .open(&doc)?;
    let current = grant.read(0, "draft.txt")?;
    assert!(
        grant
            .save(0, "draft.txt", &current.revision, "from editor")
            .is_err()
    );
    drop(locked);
    assert_eq!(std::fs::read_to_string(&doc)?, "new text");
    Ok(())
}

#[test]
fn recycle_preserves_connected_html_siblings() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let grant = Workspace::open(&[dir.path().to_owned()])?;
    std::fs::write(dir.path().join("page.html"), "hello")?;
    std::fs::create_dir(dir.path().join("page_files"))?;
    for item in ["page.html", "page_files"] {
        assert_eq!(
            grant.trash(0, item).unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
    }
    assert_eq!(grant.list(0, "")?.len(), 2);
    Ok(())
}

#[test]
#[ignore = "requires a disposable Windows profile with the Shell Recycle Bin"]
fn recycle_disposable_file() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let grant = Workspace::open(&[dir.path().to_owned()])?;
    let name = format!("code-one-recycle-{}.txt", uuid::Uuid::new_v4());
    let file = dir.path().join(&name);
    std::fs::write(&file, &name)?;
    match grant.trash(0, &name) {
        Ok(()) => {
            assert!(!file.exists());
            println!("Recycle Bin receipt for {name}");
            Ok(())
        }
        Err(e) => {
            assert_eq!(std::fs::read_to_string(&file)?, name);
            Err(e)
        }
    }
}
