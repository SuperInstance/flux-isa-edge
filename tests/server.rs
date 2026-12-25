//! The HTTP handlers, called without a socket.

use axum::body::{to_bytes, Body};
use axum::http::Request;
use flux_isa_edge::server::{build_router, AppState};
use flux_isa_edge::vm::ExecutionLimits;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;
use tower::ServiceExt;

async fn execute(limits: Value) -> Value {
    let app = build_router(AppState {
        start_time: std::time::Instant::now(),
        tiles_processed: Arc::new(RwLock::new(0)),
        constraint_violations: Arc::new(RwLock::new(0)),
        vm_limits: ExecutionLimits {
            max_steps: 50,
            max_time: Duration::from_secs(5),
            max_stack_depth: 8,
        },
        node_id: "test".into(),
    });
    let body = json!({
        "bytecode": {
            "id": "00000000-0000-0000-0000-000000000000",
            "instructions": [{"opcode": "Jump", "operand": 0.0}]
        },
        "limits": limits
    });
    let request = Request::post("/execute")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn a_request_cannot_raise_the_limits() {
    let result = execute(json!({
        "max_steps": 100_000,
        "max_time": {"secs": u64::MAX, "nanos": 0},
        "max_stack_depth": 1_000_000
    }))
    .await;
    assert_eq!(result["steps_executed"], 50);
}

#[tokio::test]
async fn a_request_can_lower_the_limits() {
    let result = execute(json!({
        "max_steps": 10,
        "max_time": {"secs": 5, "nanos": 0},
        "max_stack_depth": 8
    }))
    .await;
    assert_eq!(result["steps_executed"], 10);
}
