//! The PLATO client, against listeners on this machine only.

use flux_isa_edge::plato::client::{PlatoClient, PlatoConfig};
use flux_isa_edge::plato::sync::{start_background_sync, PlatoCache, SyncConfig};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// A local listener that answers every request with `reply`, or with nothing.
async fn listener(reply: Option<&'static str>) -> (PlatoConfig, Arc<AtomicUsize>) {
    let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", socket.local_addr().unwrap());
    let hits = Arc::new(AtomicUsize::new(0));
    let counted = hits.clone();
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((mut stream, _)) = socket.accept().await {
            counted.fetch_add(1, Ordering::SeqCst);
            match reply {
                Some(text) => {
                    let _ = stream.read(&mut [0; 4096]).await;
                    let _ = stream.write_all(text.as_bytes()).await;
                }
                None => held.push(stream),
            }
        }
    });
    let config = PlatoConfig {
        url,
        connect_timeout: Duration::from_millis(200),
        request_timeout: Duration::from_millis(200),
        max_retries: 0,
        ..Default::default()
    };
    (config, hits)
}

#[tokio::test]
async fn a_silent_server_times_out() {
    let (config, _) = listener(None).await;
    let client = PlatoClient::new_unchecked(config);
    let call = client.query("room", "*");
    let answer = tokio::time::timeout(Duration::from_secs(5), call).await;
    assert!(answer.expect("no timeout").is_err());
}

#[tokio::test]
async fn an_error_status_is_not_healthy() {
    const BODY: &str = "HTTP/1.1 500 Internal Server Error\r\nconnection: close\r\n\
        content-type: application/json\r\ncontent-length: 45\r\n\r\n\
        {\"status\":\"ok\",\"version\":\"1\",\"uptime_secs\":1}";
    let (config, _) = listener(Some(BODY)).await;
    assert!(PlatoClient::connect(config).await.is_err());
}

#[tokio::test]
async fn offline_mode_stays_offline() {
    let (config, hits) = listener(None).await;
    let _sync = start_background_sync(
        PlatoClient::new_unchecked(config),
        Arc::new(PlatoCache::new()),
        SyncConfig {
            offline_mode: true,
            ..Default::default()
        },
    );
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(hits.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_zero_sync_interval_still_syncs() {
    let (config, hits) = listener(None).await;
    let _sync = start_background_sync(
        PlatoClient::new_unchecked(config),
        Arc::new(PlatoCache::new()),
        SyncConfig {
            sync_interval: Duration::ZERO,
            ..Default::default()
        },
    );
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(hits.load(Ordering::SeqCst) > 0);
}
