//! The strings and steps HomeKit pairing is built from, shared by the client and the fake TV. They are pyatv's
//! (`auth/hap_srp.py`, `protocols/companion/auth.py` and `server_auth.py`).

use crate::crypto::{hkdf_sha512, named_nonce, open, seal, Key};
use crate::error::{Error, Result};
use crate::opack::Value;
use crate::protocol::key;
use crate::tlv8::{error, tag, Tlv};

pub const SETUP_ENCRYPT: (&str, &str) = ("Pair-Setup-Encrypt-Salt", "Pair-Setup-Encrypt-Info");
pub const SETUP_CONTROLLER_SIGN: (&str, &str) = ("Pair-Setup-Controller-Sign-Salt", "Pair-Setup-Controller-Sign-Info");
pub const SETUP_ACCESSORY_SIGN: (&str, &str) = ("Pair-Setup-Accessory-Sign-Salt", "Pair-Setup-Accessory-Sign-Info");
pub const VERIFY_ENCRYPT: (&str, &str) = ("Pair-Verify-Encrypt-Salt", "Pair-Verify-Encrypt-Info");
/// The session keys have no salt; the info names the direction.
pub const SESSION_FROM_CLIENT: (&str, &str) = ("", "ClientEncrypt-main");
pub const SESSION_FROM_TV: (&str, &str) = ("", "ServerEncrypt-main");

pub const SETUP_M5: &[u8; 8] = b"PS-Msg05";
pub const SETUP_M6: &[u8; 8] = b"PS-Msg06";
pub const VERIFY_M2: &[u8; 8] = b"PV-Msg02";
pub const VERIFY_M3: &[u8; 8] = b"PV-Msg03";

pub const METHOD_PAIR_SETUP: u8 = 0;

pub fn derive((salt, info): (&str, &str), secret: &[u8]) -> Key {
    hkdf_sha512(salt, info, secret)
}

pub fn seal_tlv(key: &Key, nonce: &[u8; 8], tlv: &Tlv) -> Vec<u8> {
    seal(key, named_nonce(nonce), &[], &tlv.encode())
}

pub fn open_tlv(key: &Key, nonce: &[u8; 8], sealed: &[u8]) -> Result<Tlv> {
    open(key, named_nonce(nonce), &[], sealed).map(|plain| Tlv::decode(&plain))
}

/// A pairing step as it travels: the TLV under `_pd`, beside whatever else the step carries.
pub fn step<const N: usize>(tlv: Tlv, extra: [(&'static str, Value); N]) -> Value {
    let mut pairs = vec![(Value::from(key::PAIRING_DATA), Value::Data(tlv.encode()))];
    pairs.extend(extra.into_iter().map(|(k, v)| (Value::from(k), v)));
    Value::Dict(pairs)
}

/// The TLV of a received step, or the error the other side put in it.
pub fn pairing_data(message: &Value) -> Result<Tlv> {
    let data = message.get(key::PAIRING_DATA).and_then(Value::as_data).ok_or(Error::Unexpected("a pairing step without pairing data"))?;
    let tlv = Tlv::decode(data);
    match tlv.get(tag::ERROR).and_then(|e| e.first().copied()) {
        None => Ok(tlv),
        Some(error::AUTHENTICATION) => Err(Error::WrongCode),
        Some(error::BACK_OFF) => Err(Error::BackOff(tlv.get(tag::BACK_OFF).map(little_endian).unwrap_or_default())),
        Some(other) => Err(Error::Refused(other)),
    }
}

fn little_endian(bytes: &[u8]) -> u64 {
    bytes.iter().rev().take(8).fold(0, |n, b| (n << 8) | u64::from(*b))
}

pub fn need<'a>(tlv: &'a Tlv, tag: u8, what: &'static str) -> Result<&'a [u8]> {
    tlv.get(tag).ok_or(Error::Unexpected(what))
}
