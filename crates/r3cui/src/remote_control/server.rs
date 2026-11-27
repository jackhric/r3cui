//! The listener: health over plain HTTP, everything else over one WebSocket after the key is proved.

use crate::app::UiAction;
use crate::command::{self, Outcome, Place};
use crate::configurator::{cleared, local, locked, missed};
use crate::{AppWindow, Configurator};
use futures_util::{SinkExt, StreamExt};
use r3ctl::{Challenge, Envelope, Hello, Reply, Request};
use slint::ComponentHandle;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::Message;

const HELLO_WAIT: Duration = Duration::from_secs(10);
const HEALTH: &[u8] = b"GET /health";

static ATTACHED: AtomicI32 = AtomicI32::new(0);

/// A client came or went: the remote shows while anyone is in.
fn attached(weak: &slint::Weak<AppWindow>, change: i32) {
    let now = ATTACHED.fetch_add(change, Ordering::SeqCst) + change;
    let _ = weak.upgrade_in_event_loop(move |app| app.global::<Configurator>().set_watched(now > 0));
}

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
    attached(&weak, 1);
    let result = requests(&mut ws, &weak, &actions).await;
    attached(&weak, -1);
    result
}

/// What a request gets back; a screenshot also hands back its PNG.
async fn answer(request: Request, weak: &slint::Weak<AppWindow>, actions: &mpsc::UnboundedSender<UiAction>) -> (Reply, Option<Vec<u8>>) {
    let error = |message: String| (Reply::Error { message }, None);
    let line = match request {
        Request::Help => return (Reply::Help { commands: command::help(Place::Network) }, None),
        Request::Run { line } => line,
    };
    let command = match command::parse(&line, Place::Network) {
        Ok(command) => command,
        Err(message) => return error(message),
    };
    match command::execute(command, weak, actions).await {
        Ok(Outcome::Done) => (Reply::Ok, None),
        Ok(Outcome::Data(value)) => (Reply::Data { value }, None),
        Ok(Outcome::Screenshot(shot)) => {
            let reply = Reply::Screenshot { width: shot.width, height: shot.height, bytes: shot.png.len() as u64, capture_ms: shot.capture_ms, encode_ms: shot.encode_ms };
            (reply, Some(shot.png))
        }
        Err(e) => error(e.to_string()),
    }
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
        let (reply, png) = answer(request.body, weak, actions).await;
        ws.send(Message::text(serde_json::to_string(&Envelope { id: request.id, body: reply })?)).await?;
        if let Some(png) = png {
            ws.send(Message::binary(png)).await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use r3ctl::HelpEntry;
    use tokio_tungstenite::{tungstenite, MaybeTlsStream, WebSocketStream};

    type Client = WebSocketStream<MaybeTlsStream<TcpStream>>;

    const KEY: &str = "ABCDE-FGHJK";

    async fn serve(key: &str) -> (u16, watch::Sender<Option<String>>) {
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let (serving, listen) = watch::channel(Some(key.to_owned()));
        let (actions, kept) = mpsc::unbounded_channel();
        std::mem::forget(kept);
        tokio::spawn(run(listen, port, slint::Weak::default(), actions));
        for _ in 0..50 {
            if TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        (port, serving)
    }

    async fn join(port: u16, typed_key: &str) -> Client {
        let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}{}", r3ctl::PATH)).await.unwrap();
        let first = ws.next().await.unwrap().unwrap();
        let Challenge::Challenge { nonce } = serde_json::from_str(first.to_text().unwrap()).unwrap();
        ws.send(Message::text(serde_json::to_string(&Hello::Hello { proof: r3ctl::proof(typed_key, &nonce) }).unwrap())).await.unwrap();
        ws
    }

    async fn ask(ws: &mut Client, request: Request) -> Reply {
        ws.send(Message::text(serde_json::to_string(&Envelope { id: 1, body: request }).unwrap())).await.unwrap();
        loop {
            match ws.next().await.expect("a reply").unwrap() {
                Message::Text(text) => return serde_json::from_str::<Envelope<Reply>>(&text).unwrap().body,
                Message::Close(_) => panic!("closed"),
                _ => {}
            }
        }
    }

    fn run_line(line: &str) -> Request {
        Request::Run { line: line.into() }
    }

    fn refused(reply: Reply) -> String {
        match reply {
            Reply::Error { message } => message,
            other => panic!("expected an error, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn a_client_runs_lines_and_is_told_what_it_may() {
        let (port, _serving) = serve(KEY).await;
        let mut ws = join(port, "abcdefghjk").await;

        let Reply::Help { commands } = ask(&mut ws, Request::Help).await else { panic!("no help") };
        let names: Vec<&str> = commands.iter().map(|c: &HelpEntry| c.name.as_str()).collect();
        assert!(names.contains(&"screenshot") && names.contains(&"hold") && !names.contains(&"quit") && !names.contains(&"snap"));
        let hold = commands.iter().find(|c| c.name == "hold").unwrap();
        assert!(hold.choices.contains(&"home".to_string()) && !hold.choices.contains(&"power".to_string()));

        let started = std::time::Instant::now();
        assert_eq!(ask(&mut ws, run_line("wait 60")).await, Reply::Ok);
        assert!(started.elapsed() >= Duration::from_millis(60), "the reply came before the wait was over");

        assert!(refused(ask(&mut ws, run_line("quit")).await).contains("steps file"));
        assert!(refused(ask(&mut ws, run_line("snap x")).await).contains("steps file"));
        assert!(refused(ask(&mut ws, run_line("key power")).await).contains("physical"));
        assert!(refused(ask(&mut ws, run_line("hold home")).await).contains("usage: hold <key> <ms>"));
        assert!(refused(ask(&mut ws, run_line("nonsense")).await).contains("no command"));
        assert_eq!(ask(&mut ws, run_line("wait 1")).await, Reply::Ok, "the connection survives refusals");
    }

    #[tokio::test]
    async fn a_wrong_key_gets_no_answers() {
        let (port, _serving) = serve(KEY).await;
        let mut ws = join(port, "ABCDE-FGHJM").await;
        ws.send(Message::text(serde_json::to_string(&Envelope { id: 1, body: Request::Help }).unwrap())).await.ok();
        let next = tokio::time::timeout(Duration::from_secs(2), ws.next()).await.expect("the server hangs up");
        assert!(matches!(next, None | Some(Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::Protocol(_) | tungstenite::Error::Io(_))) | Some(Ok(Message::Close(_)))));
    }
}
