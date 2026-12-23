use std::{net::SocketAddr, path::Path};

#[tokio::main]
async fn main() {
    let path = std::env::var("ENAMEL_DB").unwrap_or_else(|_| "data/enamel.sqlite3".into());
    let demo = std::env::args().any(|x| x == "--demo");
    let port = match std::env::var("ENAMEL_PORT") {
        Ok(value) => value.parse::<u16>().expect("ENAMEL_PORT must be 0–65535"),
        Err(std::env::VarError::NotPresent) => enamel::DEFAULT_PORT,
        Err(error) => panic!("Read ENAMEL_PORT: {error}"),
    };
    let listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], port)))
        .await
        .unwrap_or_else(|error| panic!("Bind port {port}: {error}"));
    // Port 0 asks the system for a free port, so trust the port that was actually bound.
    let addr = listener.local_addr().expect("Read listener address");
    let app = enamel::open_app_on_port(Path::new(&path), demo, addr.port())
        .expect("Open practice database");
    println!("Enamel development app: http://{addr} (local only)");
    axum::serve(listener, app).await.expect("Serve app");
}
