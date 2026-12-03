//! Remote control of r3cui: one WebSocket at `ws://<remote>:PORT/control`. The remote first sends a `Challenge`; the
//! client answers with `Hello`, proving it holds the access key without sending it; then each `Request` gets a `Reply`
//! with the same `id`. A request is a line of r3cui's command language (`Run`) or a question about it (`Help`); this
//! crate knows no command, so a new one needs no change here or in a client. A screenshot's PNG follows its reply as
//! one binary frame.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const PORT: u16 = 10780;
pub const PATH: &str = "/control";

/// The hard keys a client may press. Power is left out on purpose: switching the remote off stays a physical act.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HardKey {
    Back,
    Home,
    Menu,
    Up,
    Down,
    Left,
    Right,
    Ok,
    VolumeUp,
    VolumeDown,
    Mute,
    ChannelUp,
    ChannelDown,
    Prev,
    Play,
    Next,
    Stop,
    Record,
    Red,
    Green,
    Yellow,
    Voice,
}

impl HardKey {
    pub const ALL: [HardKey; 22] = [
        Self::Back, Self::Home, Self::Menu, Self::Up, Self::Down, Self::Left, Self::Right, Self::Ok, Self::VolumeUp, Self::VolumeDown, Self::Mute,
        Self::ChannelUp, Self::ChannelDown, Self::Prev, Self::Play, Self::Next, Self::Stop, Self::Record, Self::Red, Self::Green, Self::Yellow, Self::Voice,
    ];

    /// The name on the wire and on a command line.
    pub fn name(self) -> String {
        serde_json::to_value(self).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default()
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.name() == name)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    /// One line of the command language.
    Run { line: String },
    Help,
}

/// One command, as the remote lists it for `Help`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HelpEntry {
    pub name: String,
    /// The argument syntax, as in `hold <key> <ms>`.
    pub args: String,
    pub summary: String,
    pub example: String,
    /// The values its first argument takes, when it is a choice.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Envelope<T> {
    pub id: u64,
    #[serde(flatten)]
    pub body: T,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Reply {
    Ok,
    Error { message: String },
    /// What a command answers with, as JSON of its own shape.
    Data { value: serde_json::Value },
    Help { commands: Vec<HelpEntry> },
    /// A PNG of `bytes` follows as a binary frame.
    Screenshot { width: u32, height: u32, bytes: u64, capture_ms: f32, encode_ms: f32 },
}

/// The lines of a script, numbered from 1: a `#` starts a comment, blank lines are left out.
pub fn script_lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.lines().enumerate().filter_map(|(n, line)| {
        let line = line.split('#').next().unwrap_or("").trim();
        (!line.is_empty()).then_some((n + 1, line))
    })
}

/// Sent by the remote first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Challenge {
    Challenge { nonce: String },
}

/// The client's answer to the challenge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Hello {
    Hello { proof: String },
}

/// A key as a person writes it: the dash, spaces and the case do not matter.
pub fn canonical_key(key: &str) -> String {
    key.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).collect()
}

fn hmac_sha256(key: &[u8], message: &[u8]) -> String {
    const BLOCK: usize = 64;
    let mut k = key.to_vec();
    if k.len() > BLOCK {
        k = Sha256::digest(&k).to_vec();
    }
    k.resize(BLOCK, 0);
    let pad = |byte: u8| k.iter().map(|b| b ^ byte).collect::<Vec<u8>>();
    let inner = Sha256::new().chain_update(pad(0x36)).chain_update(message).finalize();
    let outer = Sha256::new().chain_update(pad(0x5c)).chain_update(inner).finalize();
    outer.iter().map(|b| format!("{b:02x}")).collect()
}

/// HMAC-SHA256 of `nonce` under the key's canonical form, in hex: the proof that a client holds the key.
pub fn proof(key: &str, nonce: &str) -> String {
    hmac_sha256(canonical_key(key).as_bytes(), nonce.as_bytes())
}

/// Comparing proofs in constant time, so timing reveals nothing about the right one.
pub fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_is_sha256() {
        // RFC 4231, test case 2.
        assert_eq!(hmac_sha256(b"Jefe", b"what do ya want for nothing?"), "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
    }

    #[test]
    fn the_proof_is_of_the_canonical_key() {
        let shown = proof("ABCDE-FGHJK", "n");
        assert_eq!(proof("abcdefghjk", "n"), shown);
        assert_eq!(proof(" abcde fghjk ", "n"), shown);
        assert!(same(&shown, &proof("ABCDEFGHJK", "n")));
        assert!(!same(&shown, &proof("ABCDE-FGHJM", "n")));
        assert!(!same(&shown, &proof("ABCDE-FGHJK", "m")));
    }

    #[test]
    fn messages_have_their_wire_shape() {
        let r = Envelope { id: 3, body: Request::Run { line: "hold home 800".into() } };
        assert_eq!(serde_json::to_string(&r).unwrap(), r#"{"id":3,"type":"run","line":"hold home 800"}"#);
        assert_eq!(serde_json::from_str::<Envelope<Request>>(r#"{"id":4,"type":"help"}"#).unwrap(), Envelope { id: 4, body: Request::Help });
        assert_eq!(serde_json::to_string(&Reply::Ok).unwrap(), r#"{"type":"ok"}"#);
        assert_eq!(HardKey::from_name("voice"), Some(HardKey::Voice));
        assert!(HardKey::ALL.iter().all(|k| HardKey::from_name(&k.name()) == Some(*k)));
    }

    #[test]
    fn scripts_lose_comments_and_blank_lines() {
        let lines: Vec<_> = script_lines("# a\nwait 5 # b\n\n  key ok  \n").collect();
        assert_eq!(lines, [(2, "wait 5"), (4, "key ok")]);
    }
}
