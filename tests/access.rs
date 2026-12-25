//! Who may use the server.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use flux_isa_edge::config::{check_token, for_the_log, Config};
use flux_isa_edge::server::{build_router, require_token, AppState};
use flux_isa_edge::vm::ExecutionLimits;
use std::sync::Arc;
use tokio::sync::RwLock;
use tower::ServiceExt;

const TOKEN: &str = "a-token-for-the-tests";

fn router() -> axum::Router {
    build_router(AppState {
        start_time: std::time::Instant::now(),
        tiles_processed: Arc::new(RwLock::new(0)),
        constraint_violations: Arc::new(RwLock::new(0)),
        vm_limits: ExecutionLimits::default(),
        node_id: "test".into(),
    })
}

async fn status(path: &str, sent: Option<&str>) -> StatusCode {
    let mut request = Request::get(path);
    if let Some(sent) = sent {
        request = request.header("authorization", sent);
    }
    let app = require_token(router(), TOKEN);
    let answer = app.oneshot(request.body(Body::empty()).unwrap()).await;
    answer.unwrap().status()
}

#[tokio::test]
async fn only_the_right_token_opens() {
    let right = format!("Bearer {TOKEN}");
    assert_eq!(status("/status", Some(&right)).await, StatusCode::OK);
    let longer = format!("{right}x");
    let wrong = [
        None,
        Some(""),
        Some("Bearer "),
        Some(TOKEN),
        Some(&right[..right.len() - 1]),
        Some(&longer),
        Some("Bearer A-token-for-the-tests"),
    ];
    for path in [
        "/status",
        "/execute",
        "/validate",
        "/stream",
        "/nothing-here",
    ] {
        for sent in wrong {
            assert_eq!(
                status(path, sent).await,
                StatusCode::UNAUTHORIZED,
                "{path} {sent:?}"
            );
        }
    }
    // Whoever watches over the node may ask whether it is alive.
    assert_eq!(status("/health", None).await, StatusCode::OK);
    assert_eq!(status("//health", None).await, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn other_websites_are_not_invited() {
    let request = Request::get("/status")
        .header("origin", "https://example.com")
        .body(Body::empty())
        .unwrap();
    let answer = router().oneshot(request).await.unwrap();
    assert!(!answer.headers().contains_key("access-control-allow-origin"));
}

#[test]
fn an_open_address_needs_a_token() {
    let token = || Some(TOKEN.to_string());
    for here in ["127.0.0.1", "127.0.0.2", "::1", "[::1]", "localhost"] {
        assert_eq!(check_token(here, None), Ok(None));
        assert_eq!(check_token(here, token()), Ok(token()));
    }
    for open in [
        "0.0.0.0",
        "::",
        "[::]",
        "192.168.1.5",
        "edge-node",
        "",
        "localhost.example.com",
    ] {
        assert!(check_token(open, None).is_err(), "{open}");
        assert!(check_token(open, Some(String::new())).is_err(), "{open}");
        assert_eq!(check_token(open, token()), Ok(token()));
    }
    for bad in [
        "short",
        "with spaces in the middle",
        "ends-with-a-line\n-and-more",
    ] {
        assert!(check_token("127.0.0.1", Some(bad.into())).is_err());
    }
    assert_eq!(check_token(&Config::default().bind_addr, None), Ok(None));
}

#[test]
fn the_log_shows_no_password() {
    let shown = for_the_log("https://user:secret@plato.example:8443/base?key=secret#secret");
    assert_eq!(shown, "https://plato.example:8443/base");
    for odd in ["user:secret@host", "secret", ""] {
        assert!(!for_the_log(odd).contains("secret"));
    }
}
