//! Copy the committed prefix before a chosen user turn. Run identities, approvals,
//! account bindings and native elevation belong to the original session.
use super::{Connection, Failure, Reply, db_error, invalid, missing};
use code_one_protocol::tasks::ForkPoint;
use rusqlite::{OptionalExtension, params};
pub(super) fn init(db: &Connection) -> rusqlite::Result<()> {
    // Retain the opaque destination key after deletion so a retried request cannot recreate it.
    db.execute_batch("CREATE TABLE IF NOT EXISTS fork_request(id TEXT PRIMARY KEY,source TEXT NOT NULL,point INTEGER NOT NULL,copied_through INTEGER NOT NULL DEFAULT 0);")
}
pub(super) fn list(
    db: &Connection,
    source: &str,
    query: &str,
    before: Option<i64>,
) -> Result<Reply, Failure> {
    if query.len() > 512 {
        return Err(invalid("Search terms must fit within 512 bytes."));
    }
    let mut stmt=db.prepare("WITH choices(sequence,preview) AS (
        SELECT m.sequence, CASE WHEN m.body LIKE '[[image:%]]'||char(10)||'%' THEN coalesce(nullif(trim(substr(m.body,instr(m.body,char(10))+1)),''),'Image attachment') ELSE m.body END
        FROM message m JOIN task t ON t.id=m.task_id
        WHERE m.task_id=?1 AND t.archived=0 AND m.role='user' AND trim(m.body)!='' AND (?2 IS NULL OR m.sequence<?2))
        SELECT sequence,substr(preview,1,200) FROM choices WHERE instr(lower(preview),lower(?3)) ORDER BY sequence DESC LIMIT 51").map_err(db_error)?;
    let mut rows = stmt
        .query_map(params![source, before, query.trim()], |r| {
            Ok(ForkPoint {
                sequence: r.get(0)?,
                preview: r.get(1)?,
            })
        })
        .map_err(db_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_error)?;
    let more = rows.len() > 50;
    rows.truncate(50);
    Ok(Reply::ForkPoints { rows, more })
}
fn title(name: &str) -> String {
    let base = name.trim();
    let (stem, n) = base
        .rsplit_once(" (fork #")
        .and_then(|(s, n)| Some((s, n.strip_suffix(')')?.parse::<u32>().ok()?.checked_add(1)?)))
        .unwrap_or((base, 1));
    format!(
        "{} (fork #{n})",
        if stem.is_empty() {
            "Untitled session"
        } else {
            stem
        }
    )
}
pub(super) fn create(
    db: &mut Connection,
    source: &str,
    id: &str,
    point: i64,
) -> Result<Reply, Failure> {
    if uuid::Uuid::parse_str(id).is_err() || source == id || point <= 0 {
        return Err(invalid("Invalid fork selection."));
    }
    let tx = db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(db_error)?;
    if let Some((orig,seq,active))=tx.query_row("SELECT source,point,EXISTS(SELECT 1 FROM task WHERE id=?1 AND archived=0) FROM fork_request WHERE id=?1",[id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?,r.get::<_,bool>(2)?))).optional().map_err(db_error)?{
        return if orig==source && seq==point && active{Ok(Reply::Saved)}else{Err(invalid("This fork request is no longer available."))};
    }
    if tx.query_row("SELECT EXISTS(SELECT 1 FROM task WHERE id=?1 UNION ALL SELECT 1 FROM discarded_draft WHERE id=?1)",[id],|r|r.get::<_,bool>(0)).map_err(db_error)?{
        return Err(invalid("This fork ID belongs to a different session."));
    }
    let (name,body,parts)=tx.query_row("SELECT t.title,m.body,m.attachments FROM task t JOIN message m ON m.task_id=t.id WHERE t.id=?1 AND t.archived=0 AND m.sequence=?2 AND m.role='user' AND trim(m.body)!=''",params![source,point],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,super::sent_attachments::read(r,2)?))).optional().map_err(db_error)?.ok_or_else(missing)?;
    let draft = parts
        .as_deref()
        .and_then(|v| code_one_protocol::pastes::editable(&body, v))
        .unwrap_or(body);
    if draft.len() > code_one_protocol::pastes::MAX_DRAFT_BYTES {
        return Err(invalid(
            "This message exceeds the 1.25 MiB editable draft limit.",
        ));
    }
    tx.execute(
        "INSERT INTO task(id,title,draft) VALUES(?1,?2,?3)",
        params![id, title(&name), draft],
    )
    .map_err(db_error)?;
    tx.execute(
        "INSERT INTO task_project(task,project) SELECT ?1,project FROM task_project WHERE task=?2",
        params![id, source],
    )
    .map_err(db_error)?;
    tx.execute("INSERT INTO task_checkout(task,folder,identity) SELECT ?1,folder,identity FROM task_checkout WHERE task=?2",params![id,source]).map_err(db_error)?;
    tx.execute("INSERT INTO task_tool_mode(task,mode) SELECT ?1,CASE WHEN mode='build_unrestricted' THEN 'build' ELSE mode END FROM task_tool_mode WHERE task=?2",params![id,source]).map_err(db_error)?;
    tx.execute("INSERT INTO message(task_id,role,body,attachments) SELECT ?1,role,body,attachments FROM message WHERE task_id=?2 AND sequence<?3 ORDER BY sequence",params![id,source,point]).map_err(db_error)?;
    tx.execute("INSERT INTO fork_request(id,source,point,copied_through) SELECT ?1,?2,?3,coalesce(max(sequence),0) FROM message WHERE task_id=?1",params![id,source,point]).map_err(db_error)?;
    tx.execute(
        "INSERT INTO activity(task_id,detail) VALUES(?1,?2)",
        params![
            id,
            format!("Forked from {source} before user message {point}")
        ],
    )
    .map_err(db_error)?;
    tx.commit().map_err(db_error)?;
    Ok(Reply::Saved)
}
