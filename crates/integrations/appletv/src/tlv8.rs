//! TLV8, the HomeKit pairing container: one-byte tag, one-byte length, and a value over 255 bytes split into
//! consecutive fragments of the same tag.

pub mod tag {
    pub const METHOD: u8 = 0x00;
    pub const IDENTIFIER: u8 = 0x01;
    pub const SALT: u8 = 0x02;
    pub const PUBLIC_KEY: u8 = 0x03;
    pub const PROOF: u8 = 0x04;
    pub const ENCRYPTED_DATA: u8 = 0x05;
    pub const STATE: u8 = 0x06;
    pub const ERROR: u8 = 0x07;
    pub const BACK_OFF: u8 = 0x08;
    pub const SIGNATURE: u8 = 0x0A;
    /// Apple's own: an OPACK dictionary describing the peer.
    pub const NAME: u8 = 0x11;
}

pub mod error {
    pub const AUTHENTICATION: u8 = 0x02;
    pub const BACK_OFF: u8 = 0x03;
}

const FRAGMENT: usize = 255;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tlv(Vec<(u8, Vec<u8>)>);

impl Tlv {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with(mut self, tag: u8, value: impl Into<Vec<u8>>) -> Self {
        self.0.push((tag, value.into()));
        self
    }

    pub fn get(&self, tag: u8) -> Option<&[u8]> {
        self.0.iter().find(|(t, _)| *t == tag).map(|(_, v)| v.as_slice())
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for (tag, value) in &self.0 {
            let mut chunks = value.chunks(FRAGMENT).peekable();
            if chunks.peek().is_none() {
                out.extend([*tag, 0]);
            }
            for chunk in chunks {
                out.extend([*tag, chunk.len() as u8]);
                out.extend_from_slice(chunk);
            }
        }
        out
    }

    /// Lenient about a truncated tail, as pyatv is: what is there is kept.
    pub fn decode(mut data: &[u8]) -> Self {
        let mut items: Vec<(u8, Vec<u8>)> = Vec::new();
        while let [tag, len, rest @ ..] = data {
            let (value, rest) = rest.split_at(usize::from(*len).min(rest.len()));
            match items.iter_mut().find(|(t, _)| t == tag) {
                Some((_, whole)) => whole.extend_from_slice(value),
                None => items.push((*tag, value.to_vec())),
            }
            data = rest;
        }
        Self(items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_values_take_one_item_each() {
        let tlv = Tlv::new().with(tag::METHOD, [0]).with(tag::STATE, [1]);
        assert_eq!(tlv.encode(), [0x00, 0x01, 0x00, 0x06, 0x01, 0x01]);
        assert_eq!(Tlv::decode(&tlv.encode()), tlv);
    }

    #[test]
    fn a_long_value_is_split_and_joined_again() {
        let key: Vec<u8> = (0..384u16).map(|i| i as u8).collect();
        let bytes = Tlv::new().with(tag::PUBLIC_KEY, key.clone()).with(tag::STATE, [3]).encode();
        assert_eq!((bytes[0], bytes[1], bytes[257], bytes[258]), (tag::PUBLIC_KEY, 255, tag::PUBLIC_KEY, 129));
        assert_eq!(bytes.len(), 384 + 4 + 3);
        let back = Tlv::decode(&bytes);
        assert_eq!(back.get(tag::PUBLIC_KEY), Some(key.as_slice()));
        assert_eq!(back.get(tag::STATE), Some(&[3][..]));
        assert_eq!(back.get(tag::PROOF), None);
    }
}
