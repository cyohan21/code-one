mod activity;
mod runs;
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
    let _lock = lock_profile(&root)?;
    if let Some(action @ ("--import" | "--dry-run-import")) = std::env::args().nth(1).as_deref() {
        let source = std::env::args_os()
            .nth(2)
            .ok_or_else(|| io::Error::other("Supply the path to a legacy SQLite file"))?;
        let key = std::env::args()
            .nth(3)
            .ok_or_else(|| io::Error::other("Supply a stable source profile identifier"))?;
        let store = tasks::Store::open(&root).map_err(io::Error::other)?;
        let report = store
            .migration(Path::new(&source), &key, action == "--import")
            .map_err(io::Error::other)?;
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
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
            tower_http::services::ServeDir::new(
                std::env::var_os("CODE_ONE_DIST").unwrap_or_else(|| "dist".into()),
            )
            .precompressed_gzip(),
        )
        .layer(tower_http::set_header::SetResponseHeaderLayer::overriding(
            axum::http::header::REFERRER_POLICY,
            axum::http::HeaderValue::from_static("no-referrer"),
        ));
    println!("Code: One listening on {}", listener.local_addr()?);
    axum::serve(listener, service).await
}
