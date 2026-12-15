//! A stream of Companion frames: one type byte, a 24-bit big-endian length, the payload. After pair-verify the
//! payload is sealed with ChaCha20-Poly1305, the header as its associated data and a frame counter per direction
//! as the nonce.

use crate::crypto::{counter_nonce, open, seal, Key, TAG_LEN};
use crate::error::{Error, Result};
use crate::opack::{self, Value};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

const HEADER_LEN: usize = 4;
const MAX_PAYLOAD: usize = 1 << 20;

struct Cipher {
    outgoing: Key,
    incoming: Key,
    sent: u64,
    received: u64,
}

pub struct Channel<S> {
    stream: S,
    buf: Vec<u8>,
    cipher: Option<Cipher>,
}

fn header(frame_type: u8, len: usize) -> [u8; HEADER_LEN] {
    let len = (len as u32).to_be_bytes();
    [frame_type, len[1], len[2], len[3]]
}

impl<S: AsyncRead + AsyncWrite + Unpin> Channel<S> {
    pub fn new(stream: S) -> Self {
        Self { stream, buf: Vec::new(), cipher: None }
    }

    /// Seals every frame from here on. The keys are named from this side: what it sends with, what it reads with.
    pub fn encrypt(&mut self, outgoing: Key, incoming: Key) {
        self.cipher = Some(Cipher { outgoing, incoming, sent: 0, received: 0 });
    }

    pub async fn send(&mut self, frame_type: u8, message: &Value) -> Result<()> {
        let payload = opack::pack(message);
        let mut frame = Vec::with_capacity(HEADER_LEN + payload.len() + TAG_LEN);
        match &mut self.cipher {
            // The length in the header counts the tag, and the header is what the tag is computed over.
            Some(cipher) if !payload.is_empty() => {
                let head = header(frame_type, payload.len() + TAG_LEN);
                frame.extend(head);
                frame.extend(seal(&cipher.outgoing, counter_nonce(cipher.sent), &head, &payload));
                cipher.sent += 1;
            }
            _ => {
                frame.extend(header(frame_type, payload.len()));
                frame.extend(payload);
            }
        }
        if frame.len() - HEADER_LEN > MAX_PAYLOAD {
            return Err(Error::TooLarge(frame.len() - HEADER_LEN));
        }
        self.stream.write_all(&frame).await?;
        self.stream.flush().await?;
        Ok(())
    }

    /// The next frame's type and message. Cancel-safe: bytes read so far stay in the buffer, so it can sit in a
    /// `select!`.
    pub async fn recv(&mut self) -> Result<(u8, Value)> {
        loop {
            if self.buf.len() >= HEADER_LEN {
                let len = u32::from_be_bytes([0, self.buf[1], self.buf[2], self.buf[3]]) as usize;
                if len > MAX_PAYLOAD {
                    return Err(Error::TooLarge(len));
                }
                if self.buf.len() >= HEADER_LEN + len {
                    let frame: Vec<u8> = self.buf.drain(..HEADER_LEN + len).collect();
                    let (head, payload) = frame.split_at(HEADER_LEN);
                    let plain = match &mut self.cipher {
                        Some(cipher) if !payload.is_empty() => {
                            let plain = open(&cipher.incoming, counter_nonce(cipher.received), head, payload)?;
                            cipher.received += 1;
                            plain
                        }
                        _ => payload.to_vec(),
                    };
                    return Ok((head[0], opack::unpack(&plain)?));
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
    use super::*;
    use crate::protocol::frame;
    use tokio::io::duplex;

    fn hello(n: u64) -> Value {
        Value::dict([("n", Value::Int(n)), ("text", Value::from("hello"))])
    }

    #[tokio::test]
    async fn frames_survive_being_split_and_glued() {
        let (a, mut b) = duplex(64);
        let (mut sender, _keep) = {
            let (x, y) = duplex(4096);
            (Channel::new(x), y)
        };
        sender.send(frame::UNENCRYPTED_OPACK, &hello(1)).await.unwrap();
        let mut bytes = vec![frame::PAIR_SETUP_NEXT, 0, 0, 0];
        let packed = opack::pack(&hello(2));
        bytes[3] = packed.len() as u8;
        bytes.extend(&packed);
        bytes.extend([frame::ENCRYPTED_OPACK, 0, 0, packed.len() as u8]);
        bytes.extend(&packed);
        tokio::spawn(async move {
            for chunk in bytes.chunks(3) {
                b.write_all(chunk).await.unwrap();
                tokio::task::yield_now().await;
            }
        });
        let mut ch = Channel::new(a);
        assert_eq!(ch.recv().await.unwrap(), (frame::PAIR_SETUP_NEXT, hello(2)));
        assert_eq!(ch.recv().await.unwrap(), (frame::ENCRYPTED_OPACK, hello(2)));
        assert!(matches!(ch.recv().await, Err(Error::Closed)));
    }

    #[tokio::test]
    async fn sealed_frames_open_in_order_with_the_other_sides_keys() {
        let (a, b) = duplex(4096);
        let (mut ours, mut theirs) = (Channel::new(a), Channel::new(b));
        let (up, down) = ([1u8; 32], [2u8; 32]);
        ours.encrypt(up, down);
        theirs.encrypt(down, up);
        for n in 0..3 {
            ours.send(frame::ENCRYPTED_OPACK, &hello(n)).await.unwrap();
            theirs.send(frame::ENCRYPTED_OPACK, &hello(n + 10)).await.unwrap();
        }
        for n in 0..3 {
            assert_eq!(theirs.recv().await.unwrap(), (frame::ENCRYPTED_OPACK, hello(n)));
            assert_eq!(ours.recv().await.unwrap(), (frame::ENCRYPTED_OPACK, hello(n + 10)));
        }
    }

    /// The layout a tvOS 26 TV insists on: the length counts the tag, and the counter starts the nonce.
    #[tokio::test]
    async fn a_sealed_frame_has_the_layout_the_tv_expects() {
        let (a, mut b) = duplex(4096);
        let mut ours = Channel::new(a);
        let key = [9u8; 32];
        ours.encrypt(key, key);
        ours.send(frame::ENCRYPTED_OPACK, &hello(1)).await.unwrap();
        ours.send(frame::ENCRYPTED_OPACK, &hello(2)).await.unwrap();
        let plain_len = opack::pack(&hello(1)).len();
        let mut wire = vec![0u8; 2 * (HEADER_LEN + plain_len + TAG_LEN)];
        b.read_exact(&mut wire).await.unwrap();
        let (first, second) = wire.split_at(HEADER_LEN + plain_len + TAG_LEN);
        assert_eq!(first[..HEADER_LEN], [frame::ENCRYPTED_OPACK, 0, 0, (plain_len + TAG_LEN) as u8]);
        assert_eq!(open(&key, [0; 12], &first[..HEADER_LEN], &first[HEADER_LEN..]).unwrap(), opack::pack(&hello(1)));
        assert_eq!(open(&key, [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], &second[..HEADER_LEN], &second[HEADER_LEN..]).unwrap(), opack::pack(&hello(2)));
    }

    #[tokio::test]
    async fn a_tampered_frame_and_an_oversized_one_are_refused() {
        let (a, mut b) = duplex(4096);
        let mut ch = Channel::new(a);
        ch.encrypt([1; 32], [1; 32]);
        let mut bad = vec![frame::ENCRYPTED_OPACK, 0, 0, 20];
        bad.extend([0u8; 20]);
        b.write_all(&bad).await.unwrap();
        assert!(matches!(ch.recv().await, Err(Error::Crypto(_))));
        b.write_all(&[frame::ENCRYPTED_OPACK, 0xFF, 0xFF, 0xFF]).await.unwrap();
        assert!(matches!(ch.recv().await, Err(Error::TooLarge(_))));
    }
}
