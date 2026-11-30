use axum::{Json, Router, extract::State, routing::get};
use code_one_protocol::{HELLO, Hello, VERSION};
use std::io;
use tokio::net::TcpListener;
use uuid::Uuid;

async fn hello(State(instance): State<String>) -> Json<Hello> {
    Json(Hello {
        version: VERSION,
        instance,
    })
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> io::Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let service = Router::new()
        .route(HELLO, get(hello))
        .with_state(Uuid::new_v4().to_string());
    println!("http://{}", listener.local_addr()?);
    axum::serve(listener, service).await
}
