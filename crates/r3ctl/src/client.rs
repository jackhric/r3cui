//! One connection to r3cui's remote control: the key proof, then requests and their replies.

use anyhow::{anyhow, bail, Context};
use futures_util::{SinkExt, StreamExt};
use r3ctl::{Challenge, Envelope, Hello, Reply, Request};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

pub struct Client {
    ws: WebSocketStream<MaybeTlsStream<TcpStream>>,
    next_id: u64,
}

pub struct Answer {
    pub reply: Reply,
    /// The image that follows a screenshot's reply.
    pub png: Option<Vec<u8>>,
}

const REFUSED: &str = "the remote closed the connection: wrong key, or locked for a minute after five wrong keys";

impl Client {
    pub async fn connect(host: &str, key: &str) -> anyhow::Result<Self> {
        let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{host}{}", r3ctl::PATH)).await.with_context(|| format!("connecting to {host}"))?;
        let first = ws.next().await.ok_or_else(|| anyhow!(REFUSED))??;
        let Challenge::Challenge { nonce } = serde_json::from_str(first.to_text()?)?;
        ws.send(Message::text(serde_json::to_string(&Hello::Hello { proof: r3ctl::proof(key, &nonce) })?)).await?;
        Ok(Self { ws, next_id: 1 })
    }

    pub async fn ask(&mut self, body: Request) -> anyhow::Result<Answer> {
        let id = self.next_id;
        self.next_id += 1;
        self.ws.send(Message::text(serde_json::to_string(&Envelope { id, body })?)).await?;
        let reply = loop {
            match self.ws.next().await.ok_or_else(|| anyhow!(REFUSED))?? {
                Message::Text(text) => break serde_json::from_str::<Envelope<Reply>>(&text)?.body,
                Message::Close(_) => bail!(REFUSED),
                _ => {}
            }
        };
        let png = match reply {
            Reply::Screenshot { .. } => match self.ws.next().await.ok_or_else(|| anyhow!("no image followed"))?? {
                Message::Binary(png) => Some(png),
                other => bail!("expected the image, got {other:?}"),
            },
            _ => None,
        };
        Ok(Answer { reply, png })
    }
}
