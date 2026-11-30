use super::{Failure, db_error, history_page, invalid};
use code_one_protocol::transcript::{Cursor, Match, Page};
use regex::RegexBuilder;
use rusqlite::{Connection, OpenFlags, params};
use std::path::Path;

pub(super) fn find(
    path: &Path,
    id: &str,
    query: &str,
    after: Option<Cursor>,
    reverse: bool,
) -> Result<Option<(Match, Page)>, Failure> {
    if query.is_empty() || query.len() > 512 {
        return Err(invalid("Enter up to 512 bytes of search text"));
    }
    let pattern = RegexBuilder::new(&regex::escape(query))
        .case_insensitive(true)
        .build()
        .map_err(|_| invalid("Could not search for this text"))?;
    let mut db =
        Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(db_error)?;
    let conn = db.transaction().map_err(db_error)?;
    let available: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM task WHERE id=? AND archived<>2)",
            [id],
            |row| row.get(0),
        )
        .map_err(db_error)?;
    if !available {
        return Err(super::missing());
    }
    let sql = if reverse {
        "SELECT sequence,role,body FROM message WHERE task_id=?1 AND sequence<=?2 ORDER BY sequence DESC"
    } else {
        "SELECT sequence,role,body FROM message WHERE task_id=?1 AND sequence>=?2 ORDER BY sequence"
    };
    let mut stmt = conn.prepare(sql).map_err(db_error)?;
    for (pass, cursor) in [after, None].into_iter().enumerate() {
        if pass == 1 && after.is_none() {
            break;
        }
        let bound = cursor.map_or(if reverse { i64::MAX } else { i64::MIN }, |c| c.sequence);
        let mut rows = stmt.query(params![id, bound]).map_err(db_error)?;
        while let Some(row) = rows.next().map_err(db_error)? {
            let seq = row.get::<_, i64>(0).map_err(db_error)?;
            let body: String = row.get(2).map_err(db_error)?;
            let body = if row.get_ref(1).map_err(db_error)?.as_str().ok() == Some("user") {
                code_one_protocol::images::split(&body).0
            } else {
                &body
            };
            let mut matches = pattern.find_iter(body).filter(|m| {
                cursor.is_none_or(|c| {
                    seq != c.sequence
                        || if reverse {
                            m.start() < c.offset
                        } else {
                            m.start() > c.offset
                        }
                })
            });
            let item = if reverse {
                matches.last()
            } else {
                matches.next()
            };
            if let Some(hit) = item {
                let before = &body[..hit.start()];
                let start = before.char_indices().rev().nth(47).map_or(0, |(i, _)| i);
                let after = &body[hit.end()..];
                let end = after.char_indices().nth(60).map_or(after.len(), |(i, _)| i);
                let page = history_page(&conn, id, Some((seq.saturating_sub(1), false)))?;
                return Ok(Some((
                    Match {
                        at: Cursor {
                            sequence: seq,
                            offset: hit.start(),
                        },
                        before: before[start..].into(),
                        found: hit.as_str().into(),
                        after: after[..end].into(),
                        wrapped: pass != 0,
                    },
                    page,
                )));
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn literal_search_wraps_on_unicode_boundaries_and_skips_attachment_ids() {
        let home = tempfile::tempdir().unwrap();
        let store = super::super::Store::open(home.path()).unwrap();
        let db = store.0.lock().unwrap();
        db.execute("INSERT INTO task(id,title) VALUES('a','A'),('b','B')", [])
            .unwrap();
        let body = "[[image:afa217ea-e23a-4aaf-a32b-64f3048f2057]]\nπ Æ[.] æ[.]";
        db.execute("INSERT INTO message(task_id,role,body) VALUES('b','user','Other result'),('a','user',?)",[body]).unwrap();
        drop(db);
        let path = home.path().join("code-one.sqlite");
        let step = |after, reverse| find(&path, "a", "æ[.]", after, reverse).unwrap().unwrap().0;
        let first = step(None, false);
        let second = step(Some(first.at), false);
        assert_eq!((first.at.offset, first.found.as_str()), (3, "Æ[.]"));
        assert_eq!((second.at.offset, second.found.as_str()), (9, "æ[.]"));
        assert!(step(Some(first.at), true).wrapped);
        assert!(step(Some(second.at), false).wrapped);
        for query in ["afa217ea", "Other result"] {
            assert!(find(&path, "a", query, None, false).unwrap().is_none());
        }
    }
}
