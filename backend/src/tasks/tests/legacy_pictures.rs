use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use code_one_backend::migration;
use code_one_protocol::images::split;
use rusqlite::params;
use serde_json::{Value, json};
use std::{io::Cursor, path::Path};

fn png() -> String {
    let mut out = Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(3, 2)
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    STANDARD.encode(out.into_inner())
}

fn add(db: &Connection, seq: i64, role: &str, value: Value) {
    db.execute(
        "INSERT INTO session_message VALUES(?1,'s',?2,?3,?4,?4)",
        params![format!("m{seq}"), role, value.to_string(), seq],
    )
    .unwrap();
}

fn source(path: &Path) -> Connection {
    let db = Connection::open(path).unwrap();
    db.execute_batch(
        "CREATE TABLE project(id,worktree,name,time_created);
        CREATE TABLE session_v2(id,project_id,title,time_archived,time_created);
        CREATE TABLE session_message(id,session_id,type,data,seq,time_created);
        INSERT INTO project VALUES('p','/fixtures','Pictures',0);
        INSERT INTO session_v2 VALUES('s','p','Image history',NULL,1);",
    )
    .unwrap();
    let bytes = png();
    add(
        &db,
        10,
        "user",
        json!({"files":[{"name":"first.png","mime":"image/png","data":bytes}]}),
    );
    add(
        &db,
        20,
        "assistant",
        json!({"content":[{"type":"text","text":"An answer"}]}),
    );
    add(
        &db,
        30,
        "user",
        json!({"payload":{"text":"The same caption","files":[
            {"type":"file","source":{"type":"inline"},"name":"folder/second.png","uri":format!("data:image/png;base64,{bytes}")},
            {"uri":"file:///missing","data":bytes,"mime":"image/png"},
            {"uri":"https://example.invalid/archive.png"},
            {"uri":"media:hash"},
            {"data":bytes,"mime":"image/png","source":{"type":"uri","uri":"file:///missing"}},
            {"data":bytes,"mime":"image/jpeg"},
            {"data":"iVBORw0KGgo=","mime":"image/png"}
        ]}}),
    );
    add(&db, 40, "user", json!({"text":"The same caption"}));
    db
}

fn import(store: &Store, path: &Path) -> migration::Report {
    migration::import(&mut store.0.lock().unwrap(), path, "fixture").unwrap()
}

fn session(store: &Store) -> String {
    store
        .0
        .lock()
        .unwrap()
        .query_row("SELECT id FROM task WHERE title='Image history'", [], |r| {
            r.get(0)
        })
        .unwrap()
}

fn count(store: &Store, table: &str) -> i64 {
    store
        .0
        .lock()
        .unwrap()
        .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

#[test]
fn service_pictures_reopen_export_fork_and_delete_in_order() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("source.sqlite");
    drop(source(&path));
    let home = temp.path().join("destination");
    std::fs::create_dir(&home).unwrap();
    let store = Store::open(&home).unwrap();
    let plan = migration::dry_run(&store.0.lock().unwrap(), &path, "fixture").unwrap();
    assert_eq!(plan.added["transcript-picture"], 2);
    assert_eq!(count(&store, "task"), 0);
    let applied = import(&store, &path);
    assert_eq!(plan.added, applied.added);
    assert_eq!(applied.skipped["invalid-inline-user-image"], 2);
    assert_eq!(
        applied.skipped["user-file-without-supported-inline-image"],
        4
    );
    assert!(import(&store, &path).added.is_empty());
    let id = session(&store);
    drop(store);
    let store = Store::open(&home).unwrap();
    let opened = open(&store, Command::Open { id: id.clone() });
    let rendered = opened
        .messages
        .iter()
        .map(|m| split(&m.text).0)
        .collect::<Vec<_>>();
    assert_eq!(
        rendered,
        ["", "An answer", "The same caption", "The same caption"]
    );
    let ids = opened
        .messages
        .iter()
        .flat_map(|m| split(&m.text).1)
        .collect::<Vec<_>>();
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1]);
    let Reply::SessionExport(export) = store
        .run_from(Command::ExportSession { id: id.clone() }, false)
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(export["images"][&ids[0]]["name"], "first.png");
    assert_eq!(export["images"][&ids[1]]["name"], "second.png");
    assert!(ids.iter().all(|id| export["images"][id]["data"] == png()));
    let point = export["messages"][2]["sequence"].as_i64().unwrap();
    let fork = Uuid::new_v4().to_string();
    store
        .run_from(
            Command::ForkSession {
                source: id.clone(),
                id: fork.clone(),
                point,
            },
            false,
        )
        .unwrap();
    let copied = open(&store, Command::Open { id: fork.clone() });
    assert_eq!(copied.messages.len(), 2);
    assert_eq!(split(&copied.messages[0].text).1, [ids[0].clone()]);
    assert_eq!(
        split(&copied.draft),
        ("The same caption", vec![ids[1].clone()])
    );
    for session in [id, fork] {
        store
            .run_from(
                Command::Archive {
                    id: session.clone(),
                },
                false,
            )
            .unwrap();
        store
            .run_from(Command::DeleteArchived { id: Some(session) }, false)
            .unwrap();
        assert!(import(&store, &path).added.is_empty());
    }
    assert_eq!(count(&store, "chat_image"), 0);
    assert_eq!(count(&store, "legacy_message_target"), 0);
    assert_eq!(count(&store, "task"), 0);
}

#[test]
fn old_unlinked_imports_and_late_source_turns_preserve_native_history() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("source.sqlite");
    let source = source(&path);
    let home = temp.path().join("destination");
    std::fs::create_dir(&home).unwrap();
    let store = Store::open(&home).unwrap();
    import(&store, &path);
    let id = session(&store);
    {
        let db = store.0.lock().unwrap();
        // A pre-picture import archived every payload, omitted the image-only turn and
        // recorded the mixed turn without its local sequence. Two native captions match.
        db.execute_batch("DELETE FROM legacy_message_target; DELETE FROM chat_image;
            DELETE FROM message WHERE sequence=(SELECT min(sequence) FROM message);
            DELETE FROM legacy_import WHERE kind='transcript-message' AND json_extract(original,'$[1]')='m10';
            UPDATE message SET body='Local edit' WHERE body LIKE '[[image:%';").unwrap();
        db.execute(
            "INSERT INTO message(task_id,role,body) VALUES(?,'user','The same caption')",
            [&id],
        )
        .unwrap();
    }
    let applied = import(&store, &path);
    assert_eq!(applied.skipped["unlinked-historical-image-turn"], 2);
    assert_eq!(count(&store, "chat_image"), 0);
    add(
        &source,
        5,
        "user",
        json!({"files":[{"mime":"image/png","data":png()}]}),
    );
    add(
        &source,
        50,
        "user",
        json!({"text":"Later","files":[{"mime":"image/png","data":png()}]}),
    );
    let applied = import(&store, &path);
    assert_eq!(
        applied.skipped["historical-image-turn-before-imported-history"],
        1
    );
    assert_eq!(applied.added["transcript-picture"], 1);
    assert!(import(&store, &path).added.is_empty());
    let rows = open(&store, Command::Open { id });
    assert_eq!(
        rows.messages
            .iter()
            .map(|m| split(&m.text).0)
            .collect::<Vec<_>>(),
        [
            "An answer",
            "Local edit",
            "The same caption",
            "The same caption",
            "Later"
        ]
    );
}
