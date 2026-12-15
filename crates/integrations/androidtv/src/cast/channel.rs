//! A stream of Cast messages: each a protobuf `CastMessage` after its length as four big-endian bytes.

use super::protocol::CastMessage;
use crate::error::{Error, Result};
use prost::Message;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

const PREFIX: usize = 4;
const MAX_MESSAGE: usize = 1 << 20;

pub struct CastChannel<S> {
    stream: S,
    buf: Vec<u8>,
}

impl<S: AsyncRead + AsyncWrite + Unpin> CastChannel<S> {
    pub fn new(stream: S) -> Self {
        Self { stream, buf: Vec::new() }
    }

    pub async fn send(&mut self, message: &CastMessage) -> Result<()> {
        let body = message.encode_to_vec();
        let mut frame = (body.len() as u32).to_be_bytes().to_vec();
        frame.extend(body);
        self.stream.write_all(&frame).await?;
        self.stream.flush().await?;
        Ok(())
    }

    /// Cancel-safe: bytes read so far stay in the buffer, so it can sit in a `select!`.
    pub async fn recv(&mut self) -> Result<CastMessage> {
        loop {
            if let Some(prefix) = self.buf.first_chunk::<PREFIX>() {
                let len = u32::from_be_bytes(*prefix) as usize;
                if len > MAX_MESSAGE {
                    return Err(Error::TooLarge(len));
                }
                if self.buf.len() >= PREFIX + len {
                    let message = CastMessage::decode(&self.buf[PREFIX..PREFIX + len])?;
                    self.buf.drain(..PREFIX + len);
                    return Ok(message);
                }
            }
            if self.stream.read_buf(&mut self.buf).await? == 0 {
                return Err(Error::Closed);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::protocol::{namespace, RECEIVER, SENDER};
    use super::*;
    use serde_json::json;
    use tokio::io::duplex;

    #[tokio::test]
    async fn messages_survive_being_split_and_glued() {
        let (a, mut b) = duplex(64);
        let one = CastMessage::json(SENDER, RECEIVER, namespace::HEARTBEAT, &json!({ "type": "PING" }));
        let two = CastMessage::json(SENDER, "transport-1", namespace::MEDIA, &json!({ "type": "GET_STATUS", "requestId": 2 }));
        let mut bytes = Vec::new();
        for message in [&one, &two] {
            bytes.extend((message.encoded_len() as u32).to_be_bytes());
            bytes.extend(message.encode_to_vec());
        }
        assert_eq!(bytes[..4], [0, 0, 0, one.encoded_len() as u8]);
        tokio::spawn(async move {
            for chunk in bytes.chunks(5) {
                b.write_all(chunk).await.unwrap();
                tokio::task::yield_now().await;
            }
        });
        let mut channel = CastChannel::new(a);
        assert_eq!(channel.recv().await.unwrap(), one);
        let second = channel.recv().await.unwrap();
        assert_eq!((second.destination_id.as_str(), second.payload()["requestId"].as_i64()), ("transport-1", Some(2)));
        assert!(matches!(channel.recv().await, Err(Error::Closed)));
    }

    #[tokio::test]
    async fn an_oversized_prefix_is_refused() {
        let (a, mut b) = duplex(64);
        b.write_all(&[0x7F, 0xFF, 0xFF, 0xFF]).await.unwrap();
        assert!(matches!(CastChannel::new(a).recv().await, Err(Error::TooLarge(_))));
    }
}
