use crate::crypto::{hex, unhex};
use crate::error::{Error, Result};

/// What pairing leaves behind: the TV's long-term public key and identifier, and this remote's key seed and
/// pairing identifier. Keep it: without it the TV has to be paired again.
///
/// As text it is pyatv's credentials string (`ltpk:ltsk:atv_id:client_id`, each part hexadecimal), so a pairing
/// made with `atvremote` works here and the other way round.
#[derive(Clone, PartialEq, Eq)]
pub struct Credentials {
    pub tv_public_key: Vec<u8>,
    pub seed: Vec<u8>,
    pub tv_id: Vec<u8>,
    pub client_id: Vec<u8>,
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credentials").finish_non_exhaustive()
    }
}

impl std::fmt::Display for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}:{}:{}", hex(&self.tv_public_key), hex(&self.seed), hex(&self.tv_id), hex(&self.client_id))
    }
}

impl std::str::FromStr for Credentials {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        let parts: Option<Vec<Vec<u8>>> = text.trim().split(':').map(unhex).collect();
        match parts.map(<[Vec<u8>; 4]>::try_from) {
            Some(Ok([tv_public_key, seed, tv_id, client_id])) if ![&tv_public_key, &seed, &tv_id, &client_id].iter().any(|p| p.is_empty()) => Ok(Self { tv_public_key, seed, tv_id, client_id }),
            _ => Err(Error::Credentials),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_form_is_pyatvs_and_goes_both_ways() {
        let credentials = Credentials { tv_public_key: vec![0xAA; 32], seed: vec![0xBB; 32], tv_id: b"TV".to_vec(), client_id: b"me".to_vec() };
        let text = credentials.to_string();
        assert_eq!(text, format!("{}:{}:5456:6d65", "aa".repeat(32), "bb".repeat(32)));
        assert_eq!(text.parse::<Credentials>().unwrap(), credentials);
        assert!(!format!("{credentials:?}").contains("bb"), "the seed stays out of logs");
    }

    #[test]
    fn anything_else_is_refused() {
        for bad in ["", "aa:bb:cc", "aa:bb:cc:dd:ee", "aa:bb:cc:zz", "aa::cc:dd"] {
            assert!(matches!(bad.parse::<Credentials>(), Err(Error::Credentials)), "{bad}");
        }
    }
}
