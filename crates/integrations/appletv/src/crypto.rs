//! The primitives HomeKit-style pairing is made of, on ring: HKDF-SHA512, ChaCha20-Poly1305, Ed25519 and X25519.

use crate::error::{Error, Result};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305, NONCE_LEN};
use ring::agreement::{agree_ephemeral, EphemeralPrivateKey, UnparsedPublicKey, X25519};
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{Ed25519KeyPair, KeyPair, ED25519};
use ring::{digest, hkdf};

pub const KEY_LEN: usize = 32;
pub const TAG_LEN: usize = 16;
pub type Key = [u8; KEY_LEN];

pub fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    SystemRandom::new().fill(&mut bytes).expect("the system's random source");
    bytes
}

pub fn sha512(parts: &[&[u8]]) -> Vec<u8> {
    let mut context = digest::Context::new(&digest::SHA512);
    parts.iter().for_each(|part| context.update(part));
    context.finish().as_ref().to_vec()
}

struct KeyLen;

impl hkdf::KeyType for KeyLen {
    fn len(&self) -> usize {
        KEY_LEN
    }
}

pub fn hkdf_sha512(salt: &str, info: &str, secret: &[u8]) -> Key {
    let mut key = [0u8; KEY_LEN];
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA512, salt.as_bytes()).extract(secret);
    prk.expand(&[info.as_bytes()], KeyLen).and_then(|okm| okm.fill(&mut key)).expect("32 bytes is within HKDF-SHA512's limit");
    key
}

/// A pairing message's nonce: its eight-character name after four zero bytes.
pub fn named_nonce(name: &[u8; 8]) -> [u8; NONCE_LEN] {
    let mut nonce = [0u8; NONCE_LEN];
    nonce[NONCE_LEN - name.len()..].copy_from_slice(name);
    nonce
}

/// A session frame's nonce: the frame counter, little-endian from the first byte.
pub fn counter_nonce(counter: u64) -> [u8; NONCE_LEN] {
    let mut nonce = [0u8; NONCE_LEN];
    nonce[..8].copy_from_slice(&counter.to_le_bytes());
    nonce
}

fn aead(key: &Key) -> LessSafeKey {
    LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, key).expect("a 32-byte key"))
}

pub fn seal(key: &Key, nonce: [u8; NONCE_LEN], aad: &[u8], plain: &[u8]) -> Vec<u8> {
    let mut data = plain.to_vec();
    aead(key).seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(aad), &mut data).expect("sealing within the length limit");
    data
}

pub fn open(key: &Key, nonce: [u8; NONCE_LEN], aad: &[u8], sealed: &[u8]) -> Result<Vec<u8>> {
    let mut data = sealed.to_vec();
    let len = aead(key).open_in_place(Nonce::assume_unique_for_key(nonce), Aad::from(aad), &mut data).map_err(|_| Error::Crypto("a message failed its integrity check"))?.len();
    data.truncate(len);
    Ok(data)
}

/// A long-term Ed25519 identity, kept as its 32-byte seed.
pub struct Identity(Ed25519KeyPair);

impl Identity {
    pub fn from_seed(seed: &[u8]) -> Result<Self> {
        Ed25519KeyPair::from_seed_unchecked(seed).map(Self).map_err(|_| Error::Crypto("not an Ed25519 seed"))
    }

    pub fn public(&self) -> Vec<u8> {
        self.0.public_key().as_ref().to_vec()
    }

    pub fn sign(&self, parts: &[&[u8]]) -> Vec<u8> {
        self.0.sign(&parts.concat()).as_ref().to_vec()
    }
}

pub fn verify(public: &[u8], parts: &[&[u8]], signature: &[u8]) -> bool {
    ring::signature::UnparsedPublicKey::new(&ED25519, public).verify(&parts.concat(), signature).is_ok()
}

/// One side of an X25519 exchange. The private half is used once, by `agree`.
pub struct Exchange {
    private: EphemeralPrivateKey,
    pub public: Vec<u8>,
}

impl Exchange {
    pub fn new() -> Self {
        let private = EphemeralPrivateKey::generate(&X25519, &SystemRandom::new()).expect("the system's random source");
        let public = private.compute_public_key().expect("an X25519 public key").as_ref().to_vec();
        Self { private, public }
    }

    pub fn agree(self, peer_public: &[u8]) -> Result<Vec<u8>> {
        agree_ephemeral(self.private, &UnparsedPublicKey::new(&X25519, peer_public), |shared| shared.to_vec()).map_err(|_| Error::Crypto("the key exchange failed"))
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 5869 has no SHA-512 vectors; this one is from pyatv's `hkdf_expand` (cryptography's HKDF).
    #[test]
    fn hkdf_matches_the_reference() {
        let key = hkdf_sha512("Pair-Verify-Encrypt-Salt", "Pair-Verify-Encrypt-Info", &[0x11; 32]);
        assert_eq!(hex(&key), include_str!("../tests/vectors/hkdf.hex").trim());
    }

    #[test]
    fn nonces_are_laid_out_as_the_protocol_wants() {
        assert_eq!(named_nonce(b"PS-Msg05"), *b"\0\0\0\0PS-Msg05");
        assert_eq!(counter_nonce(0x0102), [2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn sealed_data_opens_only_untouched_and_with_its_header() {
        let key = random();
        let sealed = seal(&key, counter_nonce(7), b"head", b"hello");
        assert_eq!(sealed.len(), 5 + TAG_LEN);
        assert_eq!(open(&key, counter_nonce(7), b"head", &sealed).unwrap(), b"hello");
        assert!(open(&key, counter_nonce(8), b"head", &sealed).is_err());
        assert!(open(&key, counter_nonce(7), b"tail", &sealed).is_err());
    }

    #[test]
    fn a_signature_verifies_against_its_identity_only() {
        let (me, other) = (Identity::from_seed(&random::<32>()).unwrap(), Identity::from_seed(&random::<32>()).unwrap());
        let signature = me.sign(&[b"a", b"b"]);
        assert!(verify(&me.public(), &[b"ab"], &signature));
        assert!(!verify(&other.public(), &[b"ab"], &signature));
    }

    #[test]
    fn both_sides_of_an_exchange_agree() {
        let (a, b) = (Exchange::new(), Exchange::new());
        let (a_public, b_public) = (a.public.clone(), b.public.clone());
        assert_eq!(a.agree(&b_public).unwrap(), b.agree(&a_public).unwrap());
    }

    #[test]
    fn hex_goes_both_ways() {
        assert_eq!(unhex(&hex(&[0, 0xAB, 0xFF])), Some(vec![0, 0xAB, 0xFF]));
        assert_eq!(unhex("abc"), None);
        assert_eq!(unhex("zz"), None);
    }
}
