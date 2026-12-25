use crate::bytecode::{Bytecode, ExecutionResult};
use crate::envelope;
use crate::vm::{ExecutionLimits, Vm};
use axum::{
    body::Bytes,
    extract::{
        ws::{Message, WebSocket},
        Request, State, WebSocketUpgrade,
    },
    http::{header, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::RwLock;

/// Shared server state.
#[derive(Clone)]
pub struct AppState {
    pub start_time: Instant,
    pub tiles_processed: Arc<RwLock<u64>>,
    pub constraint_violations: Arc<RwLock<u64>>,
    pub vm_limits: ExecutionLimits,
    pub node_id: String,
}

/// POST /execute request.
#[derive(Debug, Deserialize)]
pub struct ExecuteRequest {
    pub bytecode: Bytecode,
    #[serde(default)]
    pub inputs: Vec<f64>,
    #[serde(default)]
    pub limits: Option<ExecutionLimits>,
}

/// POST /validate request.
#[derive(Debug, Deserialize)]
pub struct ValidateRequest {
    pub values: Vec<f64>,
    pub min: f64,
    pub max: f64,
}

/// POST /validate response.
#[derive(Debug, Serialize)]
pub struct ValidateResponse {
    pub valid: Vec<bool>,
    pub all_valid: bool,
    pub violation_count: usize,
}

/// GET /status response.
#[derive(Debug, Serialize)]
pub struct StatusResponse {
    pub node_id: String,
    pub uptime_secs: f64,
    pub tiles_processed: u64,
    pub constraint_violations: u64,
    pub vm_limits: ExecutionLimits,
}

/// GET /health response.
#[derive(Debug, Serialize)]
pub struct HealthResponse {
    pub status: String,
    pub node_id: String,
}

/// Build the Axum router. It answers everyone who can reach it: put
/// [`require_token`] around it unless only this machine can.
///
/// It sends no CORS headers, so pages from other sites cannot read the answers.
pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/execute", post(execute_handler))
        .route("/execute/sealed", post(execute_sealed_handler))
        .route("/validate", post(validate_handler))
        .route("/status", get(status_handler))
        .route("/health", get(health_handler))
        .route("/stream", get(ws_stream_handler))
        .with_state(Arc::new(state))
}

/// Ask for `Authorization: Bearer <token>` on everything but `/health`.
pub fn require_token(router: Router, token: &str) -> Router {
    let wanted: Arc<str> = format!("Bearer {token}").into();
    router.layer(middleware::from_fn(move |request: Request, next: Next| {
        let wanted = wanted.clone();
        async move { check_token(&wanted, request, next).await }
    }))
}

async fn check_token(wanted: &str, request: Request, next: Next) -> Response {
    let sent = request.headers().get(header::AUTHORIZATION);
    let sent = sent.map_or(&b""[..], |value| value.as_bytes());
    if request.uri().path() == "/health" || same(sent, wanted.as_bytes()) {
        next.run(request).await
    } else {
        let ask = [(header::WWW_AUTHENTICATE, "Bearer")];
        (StatusCode::UNAUTHORIZED, ask).into_response()
    }
}

/// Compare without telling by the time it takes how much was right.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |all, (x, y)| all | (x ^ y)) == 0
}

type SharedState = Arc<AppState>;

async fn execute_handler(
    State(state): State<SharedState>,
    Json(req): Json<ExecuteRequest>,
) -> impl IntoResponse {
    // A request may lower the server's limits, not raise them.
    let server = &state.vm_limits;
    let limits = match req.limits {
        Some(asked) => ExecutionLimits {
            max_steps: asked.max_steps.min(server.max_steps),
            max_time: asked.max_time.min(server.max_time),
            max_stack_depth: asked.max_stack_depth.min(server.max_stack_depth),
        },
        None => server.clone(),
    };
    let mut vm = Vm::new(limits);
    vm.push_inputs(&req.inputs);

    Json(run(&state, vm, &req.bytecode).await)
}

/// POST /execute/sealed: the body is a sealed program (see [`crate::envelope`]).
/// It runs with the server's limits and no inputs.
async fn execute_sealed_handler(State(state): State<SharedState>, body: Bytes) -> Response {
    match envelope::open(&body) {
        Ok(program) => {
            let vm = Vm::new(state.vm_limits.clone());
            Json(run(&state, vm, &program).await).into_response()
        }
        Err(why) => (StatusCode::BAD_REQUEST, why.to_string()).into_response(),
    }
}

/// Run a program and count it for `/status`.
async fn run(state: &AppState, mut vm: Vm, program: &Bytecode) -> ExecutionResult {
    let result = vm.execute(program).await;

    {
        let mut tp = state.tiles_processed.write().await;
        *tp += 1;
    }
    if result.violations > 0 {
        let mut cv = state.constraint_violations.write().await;
        *cv += result.violations;
    }

    result
}

async fn validate_handler(
    State(state): State<SharedState>,
    Json(req): Json<ValidateRequest>,
) -> impl IntoResponse {
    let valid: Vec<bool> = req
        .values
        .iter()
        .map(|&v| v >= req.min && v <= req.max)
        .collect();
    let violation_count = valid.iter().filter(|&&v| !v).count();

    if violation_count > 0 {
        let mut cv = state.constraint_violations.write().await;
        *cv += violation_count as u64;
    }
    {
        let mut tp = state.tiles_processed.write().await;
        *tp += 1;
    }

    Json(ValidateResponse {
        all_valid: violation_count == 0,
        valid,
        violation_count,
    })
}

async fn status_handler(State(state): State<SharedState>) -> impl IntoResponse {
    let tp = *state.tiles_processed.read().await;
    let cv = *state.constraint_violations.read().await;
    Json(StatusResponse {
        node_id: state.node_id.clone(),
        uptime_secs: state.start_time.elapsed().as_secs_f64(),
        tiles_processed: tp,
        constraint_violations: cv,
        vm_limits: state.vm_limits.clone(),
    })
}

async fn health_handler(State(state): State<SharedState>) -> impl IntoResponse {
    Json(HealthResponse {
        status: "ok".into(),
        node_id: state.node_id.clone(),
    })
}

async fn ws_stream_handler(ws: WebSocketUpgrade) -> impl IntoResponse {
    ws.on_upgrade(handle_socket)
}

async fn handle_socket(mut socket: WebSocket) {
    // Simple echo + heartbeat for live sensor stream.
    // In production, this would broadcast sensor pipeline results.
    while let Some(msg) = socket.recv().await {
        match msg {
            Ok(Message::Text(t)) => {
                if socket.send(Message::Text(t)).await.is_err() {
                    break;
                }
            }
            Ok(Message::Ping(data)) => {
                if socket.send(Message::Pong(data)).await.is_err() {
                    break;
                }
            }
            _ => break,
        }
    }
}
