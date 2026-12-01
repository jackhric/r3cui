//! SRP-6a as HomeKit pairing uses it: the 3072-bit group of RFC 5054 with SHA-512, the user name `Pair-Setup` and
//! the code on the TV's screen as the password. The arithmetic follows srptools, the library under pyatv, down to
//! which numbers are hashed padded to the group's width (only `g` in `k`, and `A` and `B` in `u`).

use crate::crypto::sha512;
use crate::error::{Error, Result};
use num_bigint::BigUint;

const USER: &[u8] = b"Pair-Setup";
const GENERATOR: u32 = 5;
const PRIVATE_LEN: usize = 32;
const PRIME_HEX: &[u8] = b"\
FFFFFFFFFFFFFFFFC90FDAA22168C234C4C6628B80DC1CD129024E088A67CC74020BBEA63B139B22514A08798E3404DDEF9519B3CD3A431B\
302B0A6DF25F14374FE1356D6D51C245E485B576625E7EC6F44C42E9A637ED6B0BFF5CB6F406B7EDEE386BFB5A899FA5AE9F24117C4B1FE6\
49286651ECE45B3DC2007CB8A163BF0598DA48361C55D39A69163FA8FD24CF5F83655D23DCA3AD961C62F356208552BB9ED529077096966D\
670C354E4ABC9804F1746C08CA18217C32905E462E36CE3BE39E772C180E86039B2783A2EC07A28FB5C55DF06F4C52C9DE2BCBF695581718\
3995497CEA956AE515D2261898FA051015728E5A8AAAC42DAD33170D04507A33A85521ABDF1CBA64ECFB850458DBEF0A8AEA71575D060C7D\
B3970F85A6E1E4C7ABF5AE8CDB0933D71E8C94E04A25619DCEE3D2261AD2EE6BF12FFA06D98A0864D87602733EC86A64521F2B18177B200C\
BBE117577A615D6C770988C0BAD946E208E24FA074E5AB3143DB5BFCE0FD108E4B82D120A93AD2CAFFFFFFFFFFFFFFFF";

struct Group {
    n: BigUint,
    g: BigUint,
    /// k = H(N | PAD(g))
    k: BigUint,
}

fn group() -> Group {
    let n = BigUint::parse_bytes(PRIME_HEX, 16).expect("the group's prime");
    let g = BigUint::from(GENERATOR);
    let k = hash_int(&[&n.to_bytes_be(), &pad(&g, &n)]);
    Group { n, g, k }
}

fn pad(value: &BigUint, n: &BigUint) -> Vec<u8> {
    let bytes = value.to_bytes_be();
    let width = n.to_bytes_be().len();
    let mut padded = vec![0u8; width.saturating_sub(bytes.len())];
    padded.extend(bytes);
    padded
}

fn hash_int(parts: &[&[u8]]) -> BigUint {
    BigUint::from_bytes_be(&sha512(parts))
}

fn int(bytes: &[u8]) -> BigUint {
    BigUint::from_bytes_be(bytes)
}

/// x = H(s | H(I ":" P))
fn password_hash(salt: &[u8], pin: &str) -> BigUint {
    hash_int(&[salt, &sha512(&[USER, b":", pin.as_bytes()])])
}

/// u = H(PAD(A) | PAD(B))
fn scrambler(group: &Group, a_public: &BigUint, b_public: &BigUint) -> BigUint {
    hash_int(&[&pad(a_public, &group.n), &pad(b_public, &group.n)])
}

/// What both sides hold once the premaster secret S is known.
pub struct Agreed {
    /// K = H(S)
    pub key: Vec<u8>,
    /// M1 = H(H(N) xor H(g) | H(I) | s | A | B | K), the client's proof.
    pub client_proof: Vec<u8>,
    /// M2 = H(A | M1 | K), the server's.
    pub server_proof: Vec<u8>,
}

fn agreed(group: &Group, salt: &[u8], a_public: &BigUint, b_public: &BigUint, premaster: &BigUint) -> Agreed {
    let key = sha512(&[&premaster.to_bytes_be()]);
    let group_hash = hash_int(&[&group.n.to_bytes_be()]) ^ hash_int(&[&group.g.to_bytes_be()]);
    let (a_bytes, b_bytes) = (a_public.to_bytes_be(), b_public.to_bytes_be());
    let client_proof = sha512(&[&group_hash.to_bytes_be(), &hash_int(&[USER]).to_bytes_be(), salt, &a_bytes, &b_bytes, &key]);
    let server_proof = sha512(&[&a_bytes, &client_proof, &key]);
    Agreed { key, client_proof, server_proof }
}

pub struct Client {
    group: Group,
    private: BigUint,
    public: BigUint,
}

impl Client {
    pub fn new() -> Self {
        Self::with_private(&crate::crypto::random::<PRIVATE_LEN>())
    }

    fn with_private(private: &[u8]) -> Self {
        let group = group();
        let private = int(private);
        let public = group.g.modpow(&private, &group.n);
        Self { group, private, public }
    }

    /// A, as it goes on the wire.
    pub fn public(&self) -> Vec<u8> {
        self.public.to_bytes_be()
    }

    /// S = (B - k * g^x) ^ (a + u * x) % N
    pub fn agree(&self, pin: &str, salt: &[u8], server_public: &[u8]) -> Result<Agreed> {
        let Group { n, g, k } = &self.group;
        let b_public = int(server_public);
        if (&b_public % n).bits() == 0 {
            return Err(Error::Crypto("the Apple TV sent an unusable SRP key"));
        }
        let x = password_hash(salt, pin);
        let u = scrambler(&self.group, &self.public, &b_public);
        let masked = (k * g.modpow(&x, n)) % n;
        let base = ((&b_public % n) + n - masked) % n;
        let premaster = base.modpow(&(&self.private + u * x), n);
        Ok(agreed(&self.group, salt, &self.public, &b_public, &premaster))
    }
}

/// The TV's side, for the fake.
#[cfg(any(test, feature = "testing"))]
pub struct Server {
    group: Group,
    salt: Vec<u8>,
    verifier: BigUint,
    private: BigUint,
    public: BigUint,
}

#[cfg(any(test, feature = "testing"))]
impl Server {
    pub fn new(pin: &str, salt: &[u8]) -> Self {
        Self::with_private(pin, salt, &crate::crypto::random::<PRIVATE_LEN>())
    }

    /// B = (k * v + g^b) % N
    fn with_private(pin: &str, salt: &[u8], private: &[u8]) -> Self {
        let group = group();
        let verifier = group.g.modpow(&password_hash(salt, pin), &group.n);
        let private = int(private);
        let public = (&group.k * &verifier + group.g.modpow(&private, &group.n)) % &group.n;
        Self { group, salt: salt.to_vec(), verifier, private, public }
    }

    pub fn public(&self) -> Vec<u8> {
        self.public.to_bytes_be()
    }

    /// S = (A * v^u) ^ b % N
    pub fn agree(&self, client_public: &[u8]) -> Agreed {
        let n = &self.group.n;
        let a_public = int(client_public);
        let u = scrambler(&self.group, &a_public, &self.public);
        let premaster = (&a_public * self.verifier.modpow(&u, n)).modpow(&self.private, n);
        agreed(&self.group, &self.salt, &a_public, &self.public, &premaster)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::{hex, unhex};
    use std::collections::HashMap;

    /// One exchange as srptools 1.0.1 (the version pyatv pins) computes it, with fixed private values.
    fn reference() -> HashMap<&'static str, &'static str> {
        include_str!("../tests/vectors/srp.txt").lines().filter_map(|line| line.split_once(' ')).collect()
    }

    fn bytes(name: &str) -> Vec<u8> {
        let value = reference()[name];
        unhex(&if value.len().is_multiple_of(2) { value.to_string() } else { format!("0{value}") }).unwrap()
    }

    #[test]
    fn the_client_computes_what_srptools_computes() {
        let client = Client::with_private(&bytes("a"));
        assert_eq!(hex(&client.public()), reference()["A"]);
        let agreed = client.agree(reference()["pin"], &bytes("salt"), &bytes("B")).unwrap();
        assert_eq!(hex(&agreed.key), reference()["K"]);
        assert_eq!(hex(&agreed.client_proof), reference()["M1"]);
        assert_eq!(hex(&agreed.server_proof), reference()["M2"]);
    }

    #[test]
    fn the_server_computes_what_srptools_computes() {
        let server = Server::with_private(reference()["pin"], &bytes("salt"), &bytes("b"));
        assert_eq!(server.verifier.to_bytes_be(), bytes("verifier"));
        assert_eq!(hex(&server.public()), reference()["B"]);
        let agreed = server.agree(&bytes("A"));
        assert_eq!(hex(&agreed.key), reference()["K"]);
        assert_eq!(hex(&agreed.client_proof), reference()["M1"]);
    }

    #[test]
    fn a_wrong_code_gives_a_proof_the_server_does_not_expect() {
        let salt = [7u8; 16];
        let (client, server) = (Client::new(), Server::new("1234", &salt));
        let right = client.agree("1234", &salt, &server.public()).unwrap();
        let wrong = client.agree("1235", &salt, &server.public()).unwrap();
        let expected = server.agree(&client.public());
        assert_eq!(right.client_proof, expected.client_proof);
        assert_eq!(right.key, expected.key);
        assert_ne!(wrong.client_proof, expected.client_proof);
    }

    #[test]
    fn a_zero_server_key_is_refused() {
        assert!(Client::new().agree("1234", &[1; 16], &[0]).is_err());
        assert!(Client::new().agree("1234", &[1; 16], &group().n.to_bytes_be()).is_err());
    }
}
