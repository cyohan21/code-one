//! User-selected local raster images. References remain valid when a prompt is recalled in
//! another session; removing the final referencing session releases its stored image.
use base64::{Engine, engine::general_purpose::STANDARD};
use code_one_protocol::images::{self, MAX_IMAGE, Picture};
use rusqlite::{Connection, params};
pub fn init(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS chat_image(id TEXT PRIMARY KEY,owner TEXT NOT NULL,name TEXT NOT NULL,mime TEXT NOT NULL,data BLOB NOT NULL,created INTEGER NOT NULL DEFAULT(unixepoch()));
    CREATE INDEX IF NOT EXISTS chat_image_owner ON chat_image(owner);
    DELETE FROM chat_image WHERE created<unixepoch()-86400 AND NOT EXISTS(SELECT 1 FROM task WHERE id=owner)
        AND NOT EXISTS(SELECT 1 FROM task WHERE instr(draft,'[[image:'||chat_image.id||']]'))
        AND NOT EXISTS(SELECT 1 FROM message WHERE role='user' AND instr(body,'[[image:'||chat_image.id||']]'));
    CREATE TRIGGER IF NOT EXISTS chat_image_delete AFTER DELETE ON task BEGIN
        UPDATE chat_image SET owner='' WHERE owner=OLD.id;
        DELETE FROM chat_image WHERE owner='' 
        AND NOT EXISTS(SELECT 1 FROM task WHERE instr(draft,'[[image:'||chat_image.id||']]'))
        AND NOT EXISTS(SELECT 1 FROM message WHERE role='user' AND instr(body,'[[image:'||chat_image.id||']]'));
    END;")
}
pub fn put(db: &Connection, task: &str, p: &Picture) -> Result<(), String> {
    // New drafts receive a UUID before their first save. Imported sessions retain
    // their stable migration IDs and can receive attachments once they exist.
    if uuid::Uuid::parse_str(task).is_err()
        && !db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM task WHERE id=? AND archived=0)",
                [task],
                |r| r.get::<_, bool>(0),
            )
            .map_err(|e| e.to_string())?
    {
        return Err("Open a session to attach an image.".into());
    }
    if uuid::Uuid::parse_str(&p.id).is_err()
        || p.name.trim().is_empty()
        || p.name.len() > 255
        || p.name.chars().any(char::is_control)
        || p.data.len() > MAX_IMAGE.div_ceil(3) * 4
    {
        return Err("Choose a PNG, JPEG, GIF or WebP image up to 4 MiB.".into());
    }
    let data = STANDARD
        .decode(&p.data)
        .map_err(|_| "Invalid image encoding")?;
    if data.len() > MAX_IMAGE {
        return Err("Image exceeds 4 MiB.".into());
    }
    let kind =
        imagesize::image_type(&data).map_err(|_| "Choose a PNG, JPEG, GIF or WebP image.")?;
    let mime = match kind {
        imagesize::ImageType::Png => "image/png",
        imagesize::ImageType::Jpeg => "image/jpeg",
        imagesize::ImageType::Gif => "image/gif",
        imagesize::ImageType::Webp => "image/webp",
        _ => return Err("Choose a PNG, JPEG, GIF or WebP image.".into()),
    };
    let dims = imagesize::blob_size(&data).map_err(|_| "Invalid image dimensions")?;
    if dims.width == 0
        || dims.height == 0
        || dims.width.max(dims.height) > 8192
        || dims.width.saturating_mul(dims.height) > 16_000_000
    {
        return Err("Image exceeds 8192 px per side or 16 megapixels.".into());
    }
    let rows=db.execute("INSERT INTO chat_image(id,owner,name,mime,data) VALUES(?1,?2,?3,?4,?5)
        ON CONFLICT(id) DO UPDATE SET name=excluded.name WHERE owner=excluded.owner AND data=excluded.data",params![p.id,task,p.name,mime,data]).map_err(|e|e.to_string())?;
    if rows == 0 {
        return Err("Image identity changed; choose the image again.".into());
    }
    Ok(())
}
pub fn get(db: &Connection, id: &str) -> Result<Picture, String> {
    db.query_row(
        "SELECT name,mime,data FROM chat_image WHERE id=?",
        [id],
        |r| {
            let bytes: Vec<u8> = r.get(2)?;
            Ok(Picture {
                id: id.into(),
                name: r.get(0)?,
                mime: r.get(1)?,
                data: STANDARD.encode(bytes),
            })
        },
    )
    .map_err(|_| "This image is unavailable. Remove its reference or attach it again.".into())
}
fn bind(db: &Connection, run: &str, id: &str) -> Result<(), String> {
    db.execute(
        "INSERT OR IGNORE INTO run_image(run,image) VALUES(?1,?2)",
        params![run, id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}
pub fn load_run(db: &Connection, run: &str) -> Result<Vec<Picture>, String> {
    let mut q = db
        .prepare("SELECT image FROM run_image WHERE run=? ORDER BY rowid")
        .map_err(|e| e.to_string())?;
    let rows = q
        .query_map([run], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?;
    rows.map(|v| v.map_err(|e| e.to_string()).and_then(|id| get(db, &id)))
        .collect()
}
pub fn prepare(
    db: &Connection,
    run: &str,
    history: &mut Vec<(String, String)>,
) -> Result<bool, String> {
    let mut kept = std::collections::HashSet::new();
    let cutoff = history.iter().position(|(role, body)| {
        if role == "user" {
            kept.extend(images::split(body).1);
        }
        kept.len() > images::MAX_IMAGES
    });
    if let Some(n) = cutoff {
        history.truncate(n);
    }

    let mut ids = Vec::new();
    for (role, text) in history.iter_mut().rev() {
        if role != "user" {
            continue;
        }
        let (plain, attached) = images::split(text);
        let mut next = plain.to_string();
        for id in &attached {
            let idx = match ids.iter().position(|v| v == id) {
                Some(n) => n,
                None => {
                    db.query_row("SELECT 1 FROM chat_image WHERE id=?", [id], |_| Ok(()))
                        .map_err(|_| "An image is unavailable. Remove it or attach it again.")?;
                    bind(db, run, id)?;
                    ids.push(id.to_string());
                    ids.len() - 1
                }
            };
            next.push_str(&format!(" [Image {}]", idx + 1));
        }
        *text = next;
    }
    Ok(cutoff.is_some())
}
