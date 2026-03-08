use axum::{routing::{get, post}, Router};

mod routes;
mod run_manager;
#[cfg(test)]
mod routes_test;

#[tokio::main]
async fn main() {
    let state = routes::AppState {
        run_manager: run_manager::RunManager::new(),
    };

    let app = Router::new()
        .route("/runs", post(routes::post_runs))
        .route("/runs/:id", get(routes::get_run))
        .route("/runs/:id/logs", get(routes::get_run_logs))
        .route("/runs/:id/diff", get(routes::get_run_diff))
        .route("/runs/:id/stop", post(routes::post_run_stop))
        .with_state(state);

    let port = std::env::var("NOXD_PORT").unwrap_or_else(|_| "7070".to_string());
    let port = port.trim();
    let addr = format!("127.0.0.1:{port}");
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .expect("bind");

    axum::serve(listener, app).await.expect("serve");
}
