use axum::{body::Body, http::Request, routing::post, Router};
use axum::http::StatusCode;
use tower::util::ServiceExt;

use crate::routes::{post_runs, AppState};
use crate::run_manager::RunManager;

#[tokio::test]
async fn run_uses_config_path() {
    let state = AppState {
        run_manager: RunManager::new(),
    };

    let app = Router::new().route("/runs", post(post_runs)).with_state(state);

    let body = r#"{ "config_path": "pipeline.yaml" }"#;
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/runs")
                .header("content-type", "application/json")
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
}
