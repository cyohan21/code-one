mod activity;
mod runs;
mod runs_usage;
mod scheduler;
mod tasks;
use axum::{
    Json, Router,
    extract::{Request, State},
    http::StatusCode,
    middleware::{self, Next},
    response::Response,
    routing::get,
};
use code_one_protocol::{Connection, HELLO, Hello, VERSION};
use std::{
    fs,
    io::{self, Write},
    path::Path,
};
use tokio::net::TcpListener;
use uuid::Uuid;

async fn hello(State(instance): State<String>) -> Json<Hello> {
    Json(Hello {
        version: VERSION,
        instance,
    })
}

async fn authorize(
    State(connection): State<Connection>,
    request: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    check_headers(&connection, request.headers())?;
    Ok(next.run(request).await)
}

fn check_headers(
    connection: &Connection,
    headers: &axum::http::HeaderMap,
) -> Result<(), StatusCode> {
    let get = |key| headers.get(key).and_then(|v| v.to_str().ok());
    let host = format!("127.0.0.1:{}", connection.port);
    let origin = connection.origin();
    if get("host") != Some(host.as_str())
        || get("origin").is_some_and(|value| value != origin)
        || get("authorization").and_then(|v| v.strip_prefix("Bearer "))
            != Some(connection.token.as_str())
    {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(())
}

fn lock_profile(root: &Path) -> io::Result<fs::File> {
    let mut directories = fs::DirBuilder::new();
    directories.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        directories.mode(0o700);
        directories.create(root)?;
        if fs::metadata(root)?.permissions().mode() & 0o077 != 0 {
            return Err(io::Error::other(
                "Choose a private profile directory (mode 0700)",
            ));
        }
    }
    #[cfg(not(unix))]
    directories.create(root)?;
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("server.lock"))?;
    lock.try_lock()
        .map_err(|e| io::Error::other(format!("Cannot acquire the profile lock: {e}")))?;
    Ok(lock)
}

fn preview_directory() -> std::path::PathBuf {
    if let Some(path) = std::env::var_os("CODE_ONE_DIST") {
        return path.into();
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(bin) = exe.parent()
    {
        if let Some(contents) = bin.parent()
            && bin.file_name().is_some_and(|name| name == "MacOS")
            && contents.file_name().is_some_and(|name| name == "Contents")
        {
            return contents.join("Resources/preview");
        }
        let portable = bin.join("preview");
        if portable.join("index.html").is_file() {
            return portable;
        }
    }
    "dist".into()
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> io::Result<()> {
    let root = code_one_protocol::profile()?;
    if std::env::args().nth(1).as_deref() == Some("--open") {
        let registration = fs::File::open(root.join("connection.json"))?;
        let connection: Connection = serde_json::from_reader(registration)?;
        return open::that(format!(
            "{}/#connect={}",
            connection.origin(),
            connection.token
        ));
    }
    if let Some(
        action @ ("--dry-run-activity"
        | "--import-activity"
        | "--import"
        | "--dry-run-import"
        | "--review-schedule-handoff"
        | "--resume-imported-schedule"),
    ) = std::env::args().nth(1).as_deref()
    {
        use code_one_backend::migration;
        let source = std::env::args_os().nth(2).ok_or_else(|| {
            io::Error::other("Supply a legacy database, results directory or browser export")
        })?;
        let source = Path::new(&source);
        let key = std::env::args()
            .nth(3)
            .ok_or_else(|| io::Error::other("Supply a stable source profile identifier"))?;
        let id = || {
            std::env::args()
                .nth(4)
                .ok_or_else(|| io::Error::other("Supply the original schedule ID"))
        };
        let json = match action {
            "--dry-run-activity" | "--import-activity" => {
                let scope = std::env::args().nth(4).ok_or_else(|| {
                    io::Error::other(
                        "Supply the original server identifier or Code One offline preview",
                    )
                })?;
                let result = if action == "--dry-run-activity" {
                    migration::inspect_profile(&root, |db| {
                        migration::activity_logs::recover(db, source, &key, &scope, false)
                    })
                    .map_err(io::Error::other)?
                } else {
                    let _lock = lock_profile(&root)?;
                    let mut db = tasks::Store::open_database(&root).map_err(io::Error::other)?;
                    let tx = db.transaction().map_err(io::Error::other)?;
                    let report = migration::activity_logs::recover(&tx, source, &key, &scope, true)
                        .map_err(io::Error::other)?;
                    tx.commit().map_err(io::Error::other)?;
                    report
                };
                serde_json::to_value(result)?
            }
            "--dry-run-import" => serde_json::to_value(
                migration::inspect_profile(&root, |db| migration::dry_run(db, source, &key))
                    .map_err(io::Error::other)?,
            )?,
            "--review-schedule-handoff" => {
                let id = id()?;
                serde_json::to_value(
                    migration::inspect_profile(&root, |db| {
                        migration::review_schedule(db, source, &key, &id)
                    })
                    .map_err(io::Error::other)?,
                )?
            }
            "--import" => {
                let _lock = lock_profile(&root)?;
                let mut db = tasks::Store::open_database(&root).map_err(io::Error::other)?;
                serde_json::to_value(
                    migration::import(&mut db, source, &key).map_err(io::Error::other)?,
                )?
            }
            _ => {
                let id = id()?;
                let flags = std::env::args().skip(5).collect::<Vec<_>>();
                if flags.len() != 2
                    || !flags.iter().any(|v| v == "--source-paused")
                    || !flags.iter().any(|v| v == "--standalone-inbox")
                {
                    return Err(io::Error::other(
                        "Review the handoff first, then pass --source-paused and --standalone-inbox to confirm both changes",
                    ));
                }
                let _lock = lock_profile(&root)?;
                let mut db = tasks::Store::open_database(&root).map_err(io::Error::other)?;
                serde_json::to_value(
                    migration::activate_schedule(&mut db, source, &key, &id, true, true)
                        .map_err(io::Error::other)?,
                )?
            }
        };
        println!("{}", serde_json::to_string_pretty(&json)?);
        return Ok(());
    }
    let _lock = lock_profile(&root)?;
    let port = std::env::var("CODE_ONE_PORT")
        .map_or(Ok(0u16), |p| p.parse::<u16>().map_err(io::Error::other))?;
    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    let connection = Connection {
        port: listener.local_addr()?.port(),
        token: format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple()),
    };
    let mut file = tempfile::NamedTempFile::new_in(&root)?;
    serde_json::to_writer(&mut file, &connection)?;
    file.flush()?;
    file.persist(root.join("connection.json"))?;
    let store = tasks::Store::open(&root).map_err(io::Error::other)?;
    store.start_scheduler();
    let task_api = Router::new()
        .route(
            code_one_protocol::tasks::COMMAND,
            axum::routing::post(tasks::command),
        )
        .with_state(store);
    let service = Router::new()
        .route(HELLO, get(hello))
        .with_state(Uuid::new_v4().to_string())
        .merge(task_api.layer(axum::extract::DefaultBodyLimit::max(64 * 1024 * 1024)))
        .route_layer(middleware::from_fn_with_state(connection, authorize))
        .fallback_service(
            tower_http::services::ServeDir::new(preview_directory()).precompressed_gzip(),
        )
        .layer(tower_http::set_header::SetResponseHeaderLayer::overriding(
            axum::http::header::REFERRER_POLICY,
            axum::http::HeaderValue::from_static("no-referrer"),
        ));
    println!("Code: One listening on {}", listener.local_addr()?);
    axum::serve(listener, service).await
}
