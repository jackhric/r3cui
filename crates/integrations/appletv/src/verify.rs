//! Pair-verify: at the start of every connection both sides prove they hold the keys exchanged at pairing, over a
//! fresh X25519 exchange whose secret then keys the session.

use crate::channel::Channel;
use crate::credentials::Credentials;
use crate::crypto::{self, Exchange, Identity};
use crate::error::{Error, Result};
use crate::hap::{self, derive, need, open_tlv, pairing_data, seal_tlv, step};
use crate::opack::Value;
use crate::protocol::{frame, key, AUTH_TYPE_HOMEKIT};
use crate::tlv8::{tag, Tlv};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};

const STEP_TIMEOUT: Duration = Duration::from_secs(5);
const M1: u8 = 1;
const M3: u8 = 3;

async fn exchange<S: AsyncRead + AsyncWrite + Unpin>(channel: &mut Channel<S>, frame_type: u8, message: Value) -> Result<Tlv> {
    channel.send(frame_type, &message).await?;
    let (_, reply) = tokio::time::timeout(STEP_TIMEOUT, channel.recv()).await.map_err(|_| Error::Timeout)??;
    pairing_data(&reply)
}

/// Runs pair-verify and switches the channel to the session keys. A TV that is not the one paired with, or that
/// no longer knows this remote, ends it as `NotPaired`.
pub(crate) async fn verify<S: AsyncRead + AsyncWrite + Unpin>(channel: &mut Channel<S>, credentials: &Credentials) -> Result<()> {
    let identity = Identity::from_seed(&credentials.seed)?;
    let ours = Exchange::new();
    let our_public = ours.public.clone();

    let hello = step(Tlv::new().with(tag::STATE, [M1]).with(tag::PUBLIC_KEY, our_public.clone()), [(key::AUTH_TYPE, Value::Int(AUTH_TYPE_HOMEKIT))]);
    let reply = exchange(channel, frame::PAIR_VERIFY_START, hello).await?;
    let tv_public = need(&reply, tag::PUBLIC_KEY, "a verify step without a key")?.to_vec();
    let shared = ours.agree(&tv_public)?;
    let verify_key = derive(hap::VERIFY_ENCRYPT, &shared);

    let theirs = open_tlv(&verify_key, hap::VERIFY_M2, need(&reply, tag::ENCRYPTED_DATA, "a verify step without data")?).map_err(|_| Error::NotPaired)?;
    let tv_id = theirs.get(tag::IDENTIFIER).unwrap_or_default();
    let known = tv_id == credentials.tv_id && theirs.get(tag::SIGNATURE).is_some_and(|s| crypto::verify(&credentials.tv_public_key, &[&tv_public, tv_id, &our_public], s));
    if !known {
        return Err(Error::NotPaired);
    }

    let signature = identity.sign(&[&our_public, &credentials.client_id, &tv_public]);
    let proof = seal_tlv(&verify_key, hap::VERIFY_M3, &Tlv::new().with(tag::IDENTIFIER, credentials.client_id.clone()).with(tag::SIGNATURE, signature));
    match exchange(channel, frame::PAIR_VERIFY_NEXT, step(Tlv::new().with(tag::STATE, [M3]).with(tag::ENCRYPTED_DATA, proof), [])).await {
        Ok(_) => {}
        Err(Error::WrongCode | Error::Refused(_)) => return Err(Error::NotPaired),
        Err(e) => return Err(e),
    }
    channel.encrypt(derive(hap::SESSION_FROM_CLIENT, &shared), derive(hap::SESSION_FROM_TV, &shared));
    Ok(())
}
