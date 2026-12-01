use code_one_protocol::pastes::{SentAttachment, render};
use rusqlite::{Connection, Row, params, types::Type};

pub(super) fn read(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<Vec<SentAttachment>>> {
    row.get::<_, Option<String>>(column)?
        .map(|json| {
            serde_json::from_str(&json).map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(column, Type::Text, Box::new(e))
            })
        })
        .transpose()
}

pub(super) fn upgrade(db: &mut Connection) -> rusqlite::Result<()> {
    if db.column_exists(None, "message", "attachments")? {
        return Ok(());
    }
    let tx = db.transaction()?;
    tx.execute_batch("ALTER TABLE message ADD COLUMN attachments TEXT")?;
    // Older follow-ups may still have their exact draft in the run receipt.
    // Never infer boundaries from paragraphs, or choose between repeated messages.
    if tx.table_exists(None, "agent_run")? {
        let mut runs = tx.prepare("SELECT task_id,submitted FROM agent_run WHERE instr(submitted,'[[code-one:paste-sizes:')>0")?;
        let mut rows = runs.query([])?;
        let mut update = tx.prepare(
            "UPDATE message SET attachments=?3 WHERE task_id=?1 AND role='user' AND body=?2
            AND (SELECT count(*) FROM message WHERE task_id=?1 AND role='user' AND body=?2)=1",
        )?;
        while let Some(row) = rows.next()? {
            let wire: String = row.get(1)?;
            let (body, parts) = render(&wire);
            if !parts.is_empty() {
                update.execute(params![
                    row.get::<_, String>(0)?,
                    body.as_ref(),
                    serde_json::json!(parts).to_string()
                ])?;
            }
        }
    }
    tx.commit()
}
