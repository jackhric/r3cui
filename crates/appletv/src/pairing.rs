//! Pairing (HomeKit pair-setup): the TV shows a four-digit code, and typing it back proves over SRP that this
//! remote is the one in the room. Both sides then exchange long-term Ed25519 keys under the SRP key.

use crate::channel::Channel;
use crate::credentials::Credentials;
use crate::crypto::{random, verify, Identity};
use crate::endpoint::Endpoint;
use crate::error::{Error, Result};
use crate::hap::{self, derive, need, open_tlv, pairing_data, seal_tlv, step};
use crate::opack::{self, Value};
use crate::protocol::{frame, key, PASSWORD_TYPE_PIN};
use crate::srp;
use crate::tlv8::{tag, Tlv};
use std::time::Duration;
use tokio::net::TcpStream;

/// Every step is answered by the TV itself, not a person.
const STEP_TIMEOUT: Duration = Duration::from_secs(10);
pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
pub const CODE_LEN: usize = 4;

const M1: u8 = 1;
const M3: u8 = 3;
const M5: u8 = 5;

/// A pairing in progress: the TV is showing a code. Hand it to `finish`.
pub struct Pairing {
    channel: Channel<TcpStream>,
    port: u16,
    client_name: String,
    srp: srp::Client,
    salt: Vec<u8>,
    tv_public: Vec<u8>,
}

pub(crate) async fn dial(endpoint: &Endpoint) -> Result<(TcpStream, u16)> {
    let port = endpoint.resolve_port().await?;
    let tcp = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect((endpoint.host.as_str(), port))).await.map_err(|_| Error::Timeout)??;
    tcp.set_nodelay(true)?;
    Ok((tcp, port))
}

/// Connects to the TV and asks it to show its code. `client_name` is what the TV lists this remote as.
pub async fn pair(endpoint: impl Into<Endpoint>, client_name: &str) -> Result<Pairing> {
    let (tcp, port) = dial(&endpoint.into()).await?;
    let mut pairing = Pairing { channel: Channel::new(tcp), port, client_name: client_name.into(), srp: srp::Client::new(), salt: Vec::new(), tv_public: Vec::new() };
    pairing.ask_for_code().await?;
    Ok(pairing)
}

fn pin_step(tlv: Tlv) -> Value {
    step(tlv, [(key::PASSWORD_TYPE, Value::Int(PASSWORD_TYPE_PIN))])
}

fn uuid() -> String {
    let b: [u8; 16] = random();
    let hex = crate::crypto::hex(&b);
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

impl Pairing {
    /// The Companion port the TV was found on.
    pub fn port(&self) -> u16 {
        self.port
    }

    async fn exchange(&mut self, frame_type: u8, message: Value) -> Result<Tlv> {
        self.channel.send(frame_type, &message).await?;
        let (_, reply) = tokio::time::timeout(STEP_TIMEOUT, self.channel.recv()).await.map_err(|_| Error::Timeout)??;
        pairing_data(&reply)
    }

    /// M1 and M2: the TV puts a code on its screen and sends its salt and SRP key.
    async fn ask_for_code(&mut self) -> Result<()> {
        let offer = self.exchange(frame::PAIR_SETUP_START, pin_step(Tlv::new().with(tag::METHOD, [hap::METHOD_PAIR_SETUP]).with(tag::STATE, [M1]))).await?;
        self.salt = need(&offer, tag::SALT, "a pairing offer without salt")?.to_vec();
        self.tv_public = need(&offer, tag::PUBLIC_KEY, "a pairing offer without a key")?.to_vec();
        self.srp = srp::Client::new();
        Ok(())
    }

    /// Proves the code and exchanges keys. A wrong code can be retyped: the TV is asked for a new one, which it
    /// shows in place of the old.
    pub async fn finish(&mut self, code: &str) -> Result<Credentials> {
        let code = code.trim();
        if code.len() != CODE_LEN || !code.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Error::InvalidCode);
        }
        let agreed = self.srp.agree(code, &self.salt, &self.tv_public)?;

        let proof = Tlv::new().with(tag::STATE, [M3]).with(tag::PUBLIC_KEY, self.srp.public()).with(tag::PROOF, agreed.client_proof.clone());
        let proved = match self.exchange(frame::PAIR_SETUP_NEXT, pin_step(proof)).await {
            Err(Error::WrongCode) => {
                self.ask_for_code().await?;
                return Err(Error::WrongCode);
            }
            other => other?,
        };
        // Not fatal, as it is not for pyatv: the next step is sealed with the SRP key, which only a TV that knew
        // the code can open.
        if proved.get(tag::PROOF) != Some(agreed.server_proof.as_slice()) {
            tracing::warn!("appletv: the TV's SRP proof is not the expected one");
        }

        let seed: [u8; 32] = random();
        let identity = Identity::from_seed(&seed)?;
        let client_id = uuid().into_bytes();
        let signature = identity.sign(&[&derive(hap::SETUP_CONTROLLER_SIGN, &agreed.key), &client_id, &identity.public()]);
        let about = opack::pack(&Value::dict([("name", Value::from(self.client_name.as_str()))]));
        let ours = Tlv::new().with(tag::IDENTIFIER, client_id.clone()).with(tag::PUBLIC_KEY, identity.public()).with(tag::SIGNATURE, signature).with(tag::NAME, about);
        let setup_key = derive(hap::SETUP_ENCRYPT, &agreed.key);
        let sealed = seal_tlv(&setup_key, hap::SETUP_M5, &ours);

        let reply = self.exchange(frame::PAIR_SETUP_NEXT, pin_step(Tlv::new().with(tag::STATE, [M5]).with(tag::ENCRYPTED_DATA, sealed))).await?;
        let theirs = open_tlv(&setup_key, hap::SETUP_M6, need(&reply, tag::ENCRYPTED_DATA, "a last pairing step without data")?)?;
        let tv_id = need(&theirs, tag::IDENTIFIER, "a TV without an identifier")?.to_vec();
        let tv_public_key = need(&theirs, tag::PUBLIC_KEY, "a TV without a public key")?.to_vec();
        let signed = theirs.get(tag::SIGNATURE).is_some_and(|s| verify(&tv_public_key, &[&derive(hap::SETUP_ACCESSORY_SIGN, &agreed.key), &tv_id, &tv_public_key], s));
        if !signed {
            tracing::warn!("appletv: the TV's pairing signature does not verify");
        }
        Ok(Credentials { tv_public_key, seed: seed.to_vec(), tv_id, client_id })
    }
}
