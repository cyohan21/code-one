//! Crash recovery in a private per-workspace SQLite database. A checkpoint is a shared
//! immutable baseline plus a prefix/suffix patch. Older committed work stays readable while
//! large replacements upload. A concurrent editor forks a draft rather than overwriting it.
use super::{bad, field};
use crate::workspace::{Document, MAX_TEXT_BYTES, Workspace};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs, io,
    path::{Component, Path},
    time::Duration,
};
use uuid::Uuid;
fn db_error(e: impl std::fmt::Display) -> io::Error {
    io::Error::other(e.to_string())
}
fn open(location: &Path, create: bool) -> io::Result<Option<Connection>> {
    let path = location.with_extension("drafts.sqlite3");
    if !create && !path.exists() {
        return Ok(None);
    }
    fs::create_dir_all(
        path.parent()
            .ok_or_else(|| bad("Missing recovery directory"))?,
    )?;
    #[cfg(unix)]
    if create {
        use std::os::unix::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(&path)?;
    }
    let db = Connection::open(path).map_err(db_error)?;
    db.busy_timeout(Duration::from_secs(3)).map_err(db_error)?;
    db.execute_batch("PRAGMA foreign_keys=ON;PRAGMA synchronous=FULL;PRAGMA secure_delete=ON;
      CREATE TABLE IF NOT EXISTS base(rev TEXT PRIMARY KEY,source TEXT NOT NULL);
      CREATE TABLE IF NOT EXISTS draft(id TEXT PRIMARY KEY,stamp TEXT NOT NULL,root INTEGER NOT NULL,path TEXT NOT NULL,rev TEXT NOT NULL REFERENCES base(rev),prefix INTEGER NOT NULL,suffix INTEGER NOT NULL,inserted TEXT NOT NULL,at INTEGER NOT NULL);
      CREATE INDEX IF NOT EXISTS draft_file ON draft(root,path,at);
      CREATE TABLE IF NOT EXISTS part(upload TEXT,field TEXT,idx INTEGER,text TEXT NOT NULL,at INTEGER NOT NULL,owner TEXT NOT NULL,root INTEGER NOT NULL,path TEXT NOT NULL,PRIMARY KEY(upload,field,idx));
    ").map_err(db_error)?;
    Ok(Some(db))
}
fn valid_path(p: &str) -> bool {
    !p.is_empty()
        && p.len() <= 4096
        && p.split('/').all(|v| !v.is_empty() && v != "." && v != "..")
        && Path::new(p)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}
fn uuid<'a>(r: &'a Value, key: &str) -> io::Result<&'a str> {
    let s = field(r, key)?;
    Uuid::parse_str(s).map_err(db_error)?;
    Ok(s)
}
fn hash(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}
fn clean(db: &Connection) -> io::Result<()> {
    db.execute_batch("DELETE FROM base WHERE NOT EXISTS(SELECT 1 FROM draft WHERE rev=base.rev);DELETE FROM part WHERE at<unixepoch()-3600;").map_err(db_error)
}
pub(super) fn files(location: Option<&Path>, root: usize) -> io::Result<Vec<String>> {
    let Some(loc) = location else {
        return Ok(vec![]);
    };
    let Some(db) = open(loc, false)? else {
        return Ok(vec![]);
    };
    let mut q = db
        .prepare("SELECT path FROM draft WHERE root=?1 GROUP BY path ORDER BY MAX(at) DESC")
        .map_err(db_error)?;
    q.query_map([root as i64], |r| r.get(0))
        .map_err(db_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_error)
}
pub(super) fn remove(
    location: Option<&Path>,
    root: usize,
    path: &str,
    id: &str,
    stamp: &str,
) -> io::Result<()> {
    let Some(loc) = location else { return Ok(()) };
    let Some(mut db) = open(loc, false)? else {
        return Ok(());
    };
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_error)?;
    tx.execute(
        "DELETE FROM draft WHERE root=?1 AND path=?2 AND id=?3 AND stamp=?4",
        params![root as i64, path, id, stamp],
    )
    .map_err(db_error)?;
    tx.execute(
        "DELETE FROM part WHERE owner=?1 AND root=?2 AND path=?3",
        params![id, root as i64, path],
    )
    .map_err(db_error)?;
    clean(&tx)?;
    tx.commit().map_err(db_error)
}
pub(super) fn moved(location: Option<&Path>, root: usize, old: &str, new: &str) -> io::Result<()> {
    let Some(loc) = location else { return Ok(()) };
    let Some(db) = open(loc, false)? else {
        return Ok(());
    };
    db.execute("UPDATE draft SET path=?3||substr(path,length(?2)+1) WHERE root=?1 AND(path=?2 OR substr(path,1,length(?2)+1)=?2||'/')",params![root as i64,old,new]).map_err(db_error)?;
    Ok(())
}
pub(super) fn put(
    loc: &Path,
    workspace: &Workspace,
    root: usize,
    path: &str,
    r: &Value,
) -> io::Result<Value> {
    if !valid_path(path) {
        return Err(bad("Invalid recovery file path"));
    }
    let id = uuid(r, "id")?;
    let stamp = uuid(r, "stamp")?;
    let expected = field(r, "previous")?;
    let mut db = open(loc, true)?.unwrap();
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_error)?;
    if r["op"] == "draftPart" {
        let which = field(r, "field")?;
        let idx = r["index"].as_u64().unwrap_or(u64::MAX);
        let text = field(r, "data")?;
        if !matches!(which, "base" | "inserted") || idx > 256 || text.len() > 512 * 1024 {
            return Err(bad("Invalid recovery chunk"));
        }
        tx.execute(
            "INSERT OR REPLACE INTO part VALUES(?1,?2,?3,?4,unixepoch(),?5,?6,?7)",
            params![stamp, which, idx as i64, text, id, root as i64, path],
        )
        .map_err(db_error)?;
        tx.commit().map_err(db_error)?;
        return Ok(Value::Null);
    }
    let current = tx
        .query_row(
            "SELECT stamp FROM draft WHERE id=?1 AND root=?2 AND path=?3",
            params![id, root as i64, path],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .map_err(db_error)?;
    if current.as_deref() == Some(stamp) {
        return Ok(json!({"id":id,"stamp":stamp}));
    }
    let file_id =
        if current.as_deref() == Some(expected) || current.is_none() && expected.is_empty() {
            id.to_owned()
        } else {
            Uuid::new_v4().to_string()
        };
    let rev = field(r, "revision")?;
    if rev.len() != 64 || !rev.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad("Invalid recovery baseline"));
    }
    let cached = tx
        .query_row("SELECT source FROM base WHERE rev=?1", [rev], |row| {
            row.get::<_, String>(0)
        })
        .optional()
        .map_err(db_error)?;
    let base = if let Some(source) = cached {
        source
    } else {
        let from_client = r.get("base").is_some() || r.get("baseParts").is_some();
        let text = if from_client {
            payload(&tx, r, stamp, "base")?
        } else {
            match workspace.read(root, path) {
                Ok(d) if d.revision == rev => d.text,
                _ => return Ok(json!({"needBase":true})),
            }
        };
        if hash(&text) != rev {
            return Err(bad("Recovery baseline changed"));
        }
        tx.execute("INSERT INTO base VALUES(?1,?2)", params![rev, text])
            .map_err(db_error)?;
        text
    };
    let inserted = payload(&tx, r, stamp, "inserted")?;
    let prefix = r["prefix"].as_u64().unwrap_or(u64::MAX);
    let suffix = r["suffix"].as_u64().unwrap_or(u64::MAX);
    if prefix.saturating_add(suffix) > base.len() as u64
        || prefix + suffix + inserted.len() as u64 > MAX_TEXT_BYTES
        || !base.is_char_boundary(prefix as usize)
        || !base.is_char_boundary(base.len() - suffix as usize)
    {
        return Err(bad("Invalid recovery patch"));
    }
    tx.execute("INSERT INTO draft VALUES(?1,?2,?3,?4,?5,?6,?7,?8,unixepoch('subsec')*1000) ON CONFLICT(id) DO UPDATE SET stamp=excluded.stamp,rev=excluded.rev,prefix=excluded.prefix,suffix=excluded.suffix,inserted=excluded.inserted,at=excluded.at WHERE draft.root=excluded.root AND draft.path=excluded.path",
        params![file_id,stamp,root as i64,path,rev,prefix as i64,suffix as i64,inserted]).map_err(db_error)?;
    tx.execute("DELETE FROM part WHERE upload=?1", [stamp])
        .map_err(db_error)?;
    clean(&tx)?;
    tx.commit().map_err(db_error)?;
    Ok(json!({"id":file_id,"stamp":stamp}))
}
fn payload(tx: &Connection, r: &Value, stamp: &str, key: &str) -> io::Result<String> {
    if let Some(s) = r[key].as_str() {
        if s.len() as u64 > MAX_TEXT_BYTES {
            return Err(bad("Recovery data too large"));
        }
        return Ok(s.to_string());
    }
    let count = r[format!("{key}Parts")]
        .as_u64()
        .filter(|n| (1..=257).contains(n))
        .ok_or_else(|| bad("Invalid recovery upload"))?;
    let mut out = String::new();
    let mut q = tx
        .prepare("SELECT idx,text FROM part WHERE upload=?1 AND field=?2 ORDER BY idx")
        .map_err(db_error)?;
    let mut rows = q.query(params![stamp, key]).map_err(db_error)?;
    let mut seen = 0;
    while let Some(row) = rows.next().map_err(db_error)? {
        let index: i64 = row.get(0).map_err(db_error)?;
        let text: String = row.get(1).map_err(db_error)?;
        if index != seen as i64 || out.len() + text.len() > MAX_TEXT_BYTES as usize {
            return Err(bad("Invalid recovery upload"));
        }
        out.push_str(&text);
        seen += 1;
    }
    if seen != count {
        return Err(bad("Incomplete recovery upload"));
    }
    Ok(out)
}
pub(super) fn read(
    loc: Option<&Path>,
    workspace: &Workspace,
    root: usize,
    path: &str,
) -> io::Result<Value> {
    let document = workspace.read(root, path);
    let disk = match &document {
        Ok(d) => Some(d),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(_) => return document.map(|d| json!(d)),
    };
    if let Some(loc) = loc
        && let Some(db) = open(loc, false)?
    {
        let mut query=db.prepare("SELECT d.id,d.stamp,d.rev,d.prefix,d.suffix,d.inserted,b.source FROM draft d JOIN base b ON d.rev=b.rev WHERE root=?1 AND path=?2 ORDER BY at DESC,id").map_err(db_error)?;
        let mut rows = query.query(params![root as i64, path]).map_err(db_error)?;
        let total: i64 = db
            .query_row(
                "SELECT count(*) FROM draft WHERE root=?1 AND path=?2",
                params![root as i64, path],
                |row| row.get(0),
            )
            .map_err(db_error)?;
        let mut obsolete = Vec::new();
        let mut found = None;
        while let Some(row) = rows.next().map_err(db_error)? {
            let (id, stamp, rev, prefix, suffix, inserted, base): (
                String,
                String,
                String,
                usize,
                usize,
                String,
                String,
            ) = (
                row.get(0).map_err(db_error)?,
                row.get(1).map_err(db_error)?,
                row.get(2).map_err(db_error)?,
                usize::try_from(row.get::<_, i64>(3).map_err(db_error)?).map_err(db_error)?,
                usize::try_from(row.get::<_, i64>(4).map_err(db_error)?).map_err(db_error)?,
                row.get(5).map_err(db_error)?,
                row.get(6).map_err(db_error)?,
            );
            let mut work = String::with_capacity(prefix + suffix + inserted.len());
            work.push_str(
                base.get(..prefix)
                    .ok_or_else(|| bad("Invalid saved draft"))?,
            );
            work.push_str(&inserted);
            work.push_str(
                base.get(
                    base.len()
                        .checked_sub(suffix)
                        .ok_or_else(|| bad("Invalid saved draft"))?..,
                )
                .ok_or_else(|| bad("Invalid saved draft"))?,
            );
            if disk.is_some_and(|d| d.text == work) {
                obsolete.push((id, stamp));
                continue;
            }
            let mut v =
                json!({"text":work,"revision":rev,"base":base,"recovery":{"id":id,"stamp":stamp}});
            match disk {
                None => v["missing"] = json!(true),
                Some(Document { revision, text }) if &rev != revision => {
                    v["disk"] = json!({"revision":revision,"text":text})
                }
                _ => {}
            }
            v["recovery"]["copies"] = json!(total - obsolete.len() as i64);
            found = Some(v);
            break;
        }
        drop(rows);
        drop(query);
        drop(db);
        for (id, stamp) in obsolete {
            remove(Some(loc), root, path, &id, &stamp)?;
        }
        if let Some(v) = found {
            return Ok(v);
        }
    }
    document.map(|d| json!(d))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stages_large_edits_and_preserves_diverged_clients() {
        let tmp = tempfile::tempdir().unwrap();
        let ws = Workspace::open(&[tmp.path().to_owned()]).unwrap();
        fs::write(tmp.path().join("notes.txt"), "base\n").unwrap();
        let loc = tmp.path().join("recovery.json");
        let id = Uuid::new_v4().to_string();
        let mut op = json!({"op":"draftPut","id":id,"stamp":Uuid::new_v4().to_string(),"previous":"","revision":hash("base\n"),"prefix":5,"suffix":0,"inserted":"one"});
        let first = put(&loc, &ws, 0, "notes.txt", &op).unwrap();
        op["previous"] = first["stamp"].clone();
        op["stamp"] = json!(Uuid::new_v4().to_string());
        op.as_object_mut().unwrap().remove("inserted");
        op["insertedParts"] = json!(2);
        let mut part = op.clone();
        part["op"] = json!("draftPart");
        part["field"] = json!("inserted");
        part["index"] = json!(0);
        part["data"] = json!("two");
        put(&loc, &ws, 0, "notes.txt", &part).unwrap();
        assert!(put(&loc, &ws, 0, "notes.txt", &op).is_err());
        assert_eq!(
            read(Some(&loc), &ws, 0, "notes.txt").unwrap()["text"],
            "base\none"
        );
        part["index"] = json!(1);
        part["data"] = json!("!");
        put(&loc, &ws, 0, "notes.txt", &part).unwrap();
        let second = put(&loc, &ws, 0, "notes.txt", &op).unwrap();
        assert_eq!(
            read(Some(&loc), &ws, 0, "notes.txt").unwrap()["text"],
            "base\ntwo!"
        );
        op["stamp"] = json!(Uuid::new_v4().to_string());
        op["inserted"] = json!("another client");
        let fork = put(&loc, &ws, 0, "notes.txt", &op).unwrap();
        assert_ne!(fork["id"], second["id"]);
        remove(
            Some(&loc),
            0,
            "notes.txt",
            &id,
            first["stamp"].as_str().unwrap(),
        )
        .unwrap();
        assert_eq!(
            read(Some(&loc), &ws, 0, "notes.txt").unwrap()["recovery"]["copies"],
            2
        );
        remove(
            Some(&loc),
            0,
            "notes.txt",
            fork["id"].as_str().unwrap(),
            fork["stamp"].as_str().unwrap(),
        )
        .unwrap();
        fs::write(tmp.path().join("notes.txt"), "external").unwrap();
        let recovered = read(Some(&loc), &ws, 0, "notes.txt").unwrap();
        assert_eq!(recovered["base"], "base\n");
        assert_eq!(recovered["disk"]["text"], "external");
        assert_eq!(recovered["text"], "base\ntwo!");
        fs::remove_file(tmp.path().join("notes.txt")).unwrap();
        assert_eq!(
            read(Some(&loc), &ws, 0, "notes.txt").unwrap()["missing"],
            true
        );
        ws.create(0, "notes.txt", b"base\ntwo!").unwrap();
        assert!(
            read(Some(&loc), &ws, 0, "notes.txt")
                .unwrap()
                .get("recovery")
                .is_none()
        );
        assert!(files(Some(&loc), 0).unwrap().is_empty());
    }
    #[test]
    fn first_checkpoint_keeps_original_after_an_external_edit() {
        let tmp = tempfile::tempdir().unwrap();
        let ws = Workspace::open(&[tmp.path().to_owned()]).unwrap();
        let path = "notebook.ipynb";
        let loc = tmp.path().join("private.json");
        fs::write(tmp.path().join(path), "changed on disk").unwrap();
        let mut op = json!({"op":"draftPut","id":Uuid::new_v4().to_string(),"stamp":Uuid::new_v4().to_string(),"previous":"","revision":hash("original"),"prefix":0,"suffix":0,"inserted":"working copy"});
        assert_eq!(put(&loc, &ws, 0, path, &op).unwrap()["needBase"], true);
        op["base"] = json!("original");
        put(&loc, &ws, 0, path, &op).unwrap();
        let v = read(Some(&loc), &ws, 0, path).unwrap();
        assert_eq!(v["base"], "original");
        assert_eq!(v["disk"]["text"], "changed on disk");
    }
}
