use super::*;
use code_one_protocol::tasks::Conversation;
use uuid::Uuid;

fn create(store: &Store) -> String {
    let id = Uuid::new_v4().to_string();
    let cmd = Command::Create {
        id: id.clone(),
        prompt: "A private sample".into(),
        mode: None,
    };
    assert!(matches!(
        store.run_from(cmd, false),
        Ok(Reply::Conversation(_))
    ));
    id
}
fn open(store: &Store, cmd: Command) -> Conversation {
    match store.run_from(cmd, false).unwrap() {
        Reply::Conversation(value) => value,
        _ => panic!("expected a conversation"),
    }
}

#[test]
fn paging_preserves_message_order_and_draft_on_reopen() {
    let home = tempfile::tempdir().unwrap();
    let store = Store::open(home.path()).unwrap();
    let id = create(&store);
    let mut db = store.0.lock().unwrap();
    let tx = db.transaction().unwrap();
    for i in 0..155 {
        tx.execute(
            "INSERT INTO message(task_id,role,body) VALUES(?1,'assistant',?2)",
            params![id, i.to_string()],
        )
        .unwrap();
    }
    tx.commit().unwrap();
    drop(db);
    store
        .run_from(
            Command::Draft {
                id: id.clone(),
                previous: String::new(),
                text: "Continue here".into(),
            },
            false,
        )
        .unwrap();
    let newest = open(&store, Command::Open { id: id.clone() });
    let previous = open(
        &store,
        Command::History {
            id: id.clone(),
            anchor: newest.older.unwrap(),
            older: true,
        },
    );
    assert_eq!(previous.messages.last().unwrap().text, "94");
    assert_eq!(newest.messages.first().unwrap().text, "95");
    let again = open(
        &store,
        Command::History {
            id: id.clone(),
            anchor: previous.newer.unwrap(),
            older: false,
        },
    );
    assert_eq!(again.messages.last().unwrap().text, "154");
    drop(store);
    let store = Store::open(home.path()).unwrap();
    assert_eq!(open(&store, Command::Open { id }).draft, "Continue here");
}

#[test]
fn bulk_archival_actions_update_private_logs_and_preserve_active_tasks() {
    let home = tempfile::tempdir().unwrap();
    let store = Store::open(home.path()).unwrap();
    let id = create(&store);
    let active = create(&store);
    let log = home.path().join("activity").join(format!("{id}.log"));
    let archive = || {
        store
            .run_from(Command::Archive { id: id.clone() }, false)
            .unwrap()
    };
    archive();
    assert!(
        std::fs::read_to_string(&log)
            .unwrap()
            .contains("Task archived")
    );
    store
        .run_from(Command::RestoreArchive { id: None }, false)
        .unwrap();
    assert!(
        std::fs::read_to_string(&log)
            .unwrap()
            .contains("Task restored")
    );
    archive();
    store
        .run_from(Command::DeleteArchived { id: None }, false)
        .unwrap();
    assert!(!log.exists());
    assert!(store.run_from(Command::Open { id }, false).is_err());
    assert_eq!(open(&store, Command::Open { id: active }).messages.len(), 1);
}
