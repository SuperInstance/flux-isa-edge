//! The HTTP handlers, called without a socket.

use axum::body::{to_bytes, Body};
use axum::http::Request;
use flux_isa_edge::bytecode::Bytecode;
use flux_isa_edge::envelope::seal;
use flux_isa_edge::instruction::Instruction;
use flux_isa_edge::opcode::OpCode;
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

async fn post_sealed(body: Vec<u8>) -> (u16, String) {
    let app = build_router(AppState {
        start_time: std::time::Instant::now(),
        tiles_processed: Arc::new(RwLock::new(0)),
        constraint_violations: Arc::new(RwLock::new(0)),
        vm_limits: ExecutionLimits::default(),
        node_id: "test".into(),
    });
    let request = Request::post("/execute/sealed")
        .body(Body::from(body))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    let status = response.status().as_u16();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, String::from_utf8_lossy(&bytes).into())
}

#[tokio::test]
async fn a_sealed_program_runs_and_a_bare_one_does_not() {
    let program = Bytecode::new(vec![
        Instruction::with_operand(OpCode::Push, 2.0),
        Instruction::with_operand(OpCode::Push, 3.0),
        Instruction::new(OpCode::Add),
    ]);
    let (status, body) = post_sealed(seal(&program)).await;
    assert_eq!(status, 200, "{body}");
    let result: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(result["final_stack"], json!([5.0]));

    let (status, body) = post_sealed(program.encode()).await;
    assert_eq!(status, 400, "{body}");
    assert!(body.contains("not a FLUX envelope"), "{body}");
}
