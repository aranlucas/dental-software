use std::{net::SocketAddr, path::Path};

#[tokio::main]
async fn main() {
    let path = std::env::var("ENAMEL_DB").unwrap_or_else(|_| "data/enamel.sqlite3".into());
    let demo = std::env::args().any(|x| x == "--demo");
    let app = enamel::open_app(Path::new(&path), demo).expect("Open practice database");
    let addr = SocketAddr::from(([127, 0, 0, 1], 3000));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("Bind port 3000");
    println!("Enamel development app: http://{addr} (local only)");
    axum::serve(listener, app).await.expect("Serve app");
}
