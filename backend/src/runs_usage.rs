//! Retain each completed provider response, including intermediate tool turns.
use code_one_protocol::response_usage::{ResponseUsage, SessionUsage};
use rusqlite::{Connection, params};

pub(crate) fn init(db: &Connection) -> rusqlite::Result<()> {
    let tx = db.unchecked_transaction()?;
    if !tx.table_exists(None, "response_receipt")? {
        tx.execute_batch("CREATE TABLE response_receipt(run TEXT NOT NULL REFERENCES agent_run(id) ON DELETE CASCADE, receipt TEXT NOT NULL);
            CREATE INDEX response_receipt_run ON response_receipt(run);
            INSERT INTO response_receipt SELECT id,response_usage FROM agent_run WHERE response_usage IS NOT NULL;")?;
    }
    tx.commit()
}

pub(crate) fn record(db: &Connection, run: &str, receipt: Option<&str>) -> rusqlite::Result<()> {
    if let Some(receipt) = receipt {
        db.execute(
            "INSERT INTO response_receipt VALUES(?,?)",
            params![run, receipt],
        )?;
    }
    Ok(())
}

pub(crate) fn session(db: &Connection, task: &str) -> rusqlite::Result<SessionUsage> {
    let mut stmt = db.prepare(
        "SELECT r.receipt FROM agent_run a JOIN response_receipt r ON r.run=a.id WHERE a.task_id=?",
    )?;
    let mut rows = stmt.query([task])?;
    let mut usage = SessionUsage::default();
    while let Some(row) = rows.next()? {
        let raw = row.get_ref(0)?.as_str()?;
        let receipt: ResponseUsage = serde_json::from_str(raw).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?;
        usage.receipts += 1;
        for (value, sum, count) in [
            (receipt.total, &mut usage.tokens, &mut usage.with_tokens),
            (
                receipt.usd_ticks,
                &mut usage.usd_ticks,
                &mut usage.with_cost,
            ),
        ] {
            if let Some(value) = value {
                *sum = if *count == 0 {
                    Some(value)
                } else {
                    sum.and_then(|total| total.checked_add(value))
                };
                *count += 1;
            }
        }
    }
    Ok(usage)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retained_receipts_count_tool_continuations_and_cascade() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(r#"PRAGMA foreign_keys=ON;
            CREATE TABLE agent_run(id TEXT PRIMARY KEY,task_id TEXT,response_usage TEXT);
            INSERT INTO agent_run VALUES('run','one','{"total":14}'),('other','two','{"total":900}');"#).unwrap();
        init(&db).unwrap();
        init(&db).unwrap();
        for _ in 0..2 {
            record(&db, "run", Some(r#"{"total":4,"usd_ticks":12}"#)).unwrap();
        }
        let usage = session(&db, "one").unwrap();
        assert_eq!(
            (usage.receipts, usage.tokens, usage.with_tokens),
            (3, Some(22), 3)
        );
        assert_eq!((usage.usd_ticks, usage.with_cost), (Some(24), 2));
        db.execute("DELETE FROM agent_run WHERE task_id='one'", [])
            .unwrap();
        assert_eq!(session(&db, "one").unwrap().receipts, 0);
        assert_eq!(session(&db, "two").unwrap().tokens, Some(900));
    }
}
