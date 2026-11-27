//! The listener: health over plain HTTP, everything else over one WebSocket after the key is proved.

use super::act;
use crate::app::UiAction;
use crate::configurator::{cleared, local, locked, missed};
use crate::AppWindow;
use futures_util::{SinkExt, StreamExt};
use r3ctl::{Challenge, Envelope, Hello, Reply, Request};
use std::net::SocketAddr;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::Message;

const HELLO_WAIT: Duration = Duration::from_secs(10);
const HEALTH: &[u8] = b"GET /health";

/// Listens while there is a key, stops while there is none.
pub(crate) async fn run(mut listen: watch::Receiver<Option<String>>, port: u16, weak: slint::Weak<AppWindow>, actions: mpsc::UnboundedSender<UiAction>) {
    loop {
        let key = listen.borrow_and_update().clone();
        let Some(key) = key else {
            if listen.changed().await.is_err() {
                return;
            }
            continue;
        };
        let addr = SocketAddr::from(([0, 0, 0, 0], port));
        let listener = match TcpListener::bind(addr).await {
            Ok(l) => l,
            Err(e) => {
                tracing::error!("remote control: cannot listen on {addr}: {e}");
                if listen.changed().await.is_err() {
                    return;
                }
                continue;
            }
        };
        tracing::info!("remote control: listening on {addr}");
        loop {
            tokio::select! {
                changed = listen.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    tracing::info!("remote control: stopped listening");
                    break;
                }
                accepted = listener.accept() => {
                    let Ok((stream, peer)) = accepted else { continue };
                    if !local(peer.ip()) {
                        tracing::warn!("remote control: refused {peer}: not on the local network");
                        continue;
                    }
                    let (key, weak, actions) = (key.clone(), weak.clone(), actions.clone());
                    tokio::spawn(async move {
                        if let Err(e) = connection(stream, &key, weak, actions).await {
                            tracing::info!("remote control: {peer}: {e}");
                        }
                    });
                }
            }
        }
    }
}

async fn connection(mut stream: TcpStream, key: &str, weak: slint::Weak<AppWindow>, actions: mpsc::UnboundedSender<UiAction>) -> anyhow::Result<()> {
    let mut first = [0u8; HEALTH.len()];
    let n = stream.peek(&mut first).await?;
    if first[..n] == *HEALTH {
        let body = b"r3cui\n";
        let head = format!("HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
        stream.write_all(head.as_bytes()).await?;
        stream.write_all(body).await?;
        return Ok(());
    }
    let mut ws = tokio_tungstenite::accept_async(stream).await?;
    if locked() {
        anyhow::bail!("locked after wrong keys");
    }
    let mut nonce = [0u8; 16];
    getrandom::getrandom(&mut nonce)?;
    let nonce: String = nonce.iter().map(|b| format!("{b:02x}")).collect();
    ws.send(Message::text(serde_json::to_string(&Challenge::Challenge { nonce: nonce.clone() })?)).await?;
    let hello = tokio::time::timeout(HELLO_WAIT, ws.next()).await?.ok_or_else(|| anyhow::anyhow!("gone before hello"))??;
    let Hello::Hello { proof } = serde_json::from_str(hello.to_text()?)?;
    if !r3ctl::same(&proof, &r3ctl::proof(key, &nonce)) {
        missed();
        anyhow::bail!("wrong key");
    }
    cleared();
    tracing::info!("remote control: a client is in");
    act::attached(&weak, 1);
    let result = requests(&mut ws, &weak, &actions).await;
    act::attached(&weak, -1);
    result
}

async fn requests(ws: &mut tokio_tungstenite::WebSocketStream<TcpStream>, weak: &slint::Weak<AppWindow>, actions: &mpsc::UnboundedSender<UiAction>) -> anyhow::Result<()> {
    while let Some(message) = ws.next().await {
        let message = message?;
        let Message::Text(text) = message else {
            if message.is_close() {
                break;
            }
            continue;
        };
        let request: Envelope<Request> = match serde_json::from_str(&text) {
            Ok(r) => r,
            Err(e) => {
                let reply = Envelope { id: 0, body: Reply::Error { message: format!("not a request: {e}") } };
                ws.send(Message::text(serde_json::to_string(&reply)?)).await?;
                continue;
            }
        };
        let (reply, png) = act::run(request.body, weak, actions).await;
        ws.send(Message::text(serde_json::to_string(&Envelope { id: request.id, body: reply })?)).await?;
        if let Some(png) = png {
            ws.send(Message::binary(png)).await?;
        }
    }
    Ok(())
}
