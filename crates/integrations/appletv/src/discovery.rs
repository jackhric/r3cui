//! Finding the Companion port. It is not fixed, so the TV is asked for it: one DNS-SD question for
//! `_companion-link._tcp.local`, sent straight to the TV's own mDNS port rather than to the multicast group, which
//! is how pyatv scans a known address (`core/mdns.py`, `unicast`). No multicast socket, no mDNS daemon.

use crate::error::{Error, Result};
use std::time::Duration;
use tokio::net::UdpSocket;

const MDNS_PORT: u16 = 5353;
const SERVICE: &str = "_companion-link._tcp.local";
const ATTEMPTS: usize = 3;
const ATTEMPT_WAIT: Duration = Duration::from_secs(1);

const QUERY_ID: u16 = 0x35FF;
const TYPE_PTR: u16 = 12;
const TYPE_SRV: u16 = 33;
/// Class IN, with the bit asking for a unicast answer.
const CLASS_IN_UNICAST: u16 = 0x8001;
const HEADER_LEN: usize = 12;
const POINTER: u8 = 0xC0;
const MAX_POINTERS: usize = 16;

pub async fn companion_port(host: &str) -> Result<u16> {
    lookup(host, MDNS_PORT).await
}

async fn lookup(host: &str, dns_port: u16) -> Result<u16> {
    let target = tokio::net::lookup_host((host, dns_port)).await?.next().ok_or(Error::NotFound)?;
    let socket = UdpSocket::bind(if target.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" }).await?;
    socket.connect(target).await?;
    let question = query();
    let mut packet = [0u8; 4096];
    for _ in 0..ATTEMPTS {
        socket.send(&question).await?;
        let answered = tokio::time::timeout(ATTEMPT_WAIT, async {
            loop {
                // A refused datagram surfaces here as an error: nothing listens, so there is nothing to wait for.
                let len = socket.recv(&mut packet).await?;
                if let Some(port) = srv_port(&packet[..len]) {
                    return Ok::<u16, std::io::Error>(port);
                }
            }
        })
        .await;
        match answered {
            Ok(Ok(port)) => return Ok(port),
            Ok(Err(_)) => return Err(Error::NotFound),
            Err(_) => {}
        }
    }
    Err(Error::NotFound)
}

fn query() -> Vec<u8> {
    let mut packet = Vec::new();
    packet.extend(QUERY_ID.to_be_bytes());
    packet.extend([0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
    for label in SERVICE.split('.') {
        packet.push(label.len() as u8);
        packet.extend(label.as_bytes());
    }
    packet.push(0);
    packet.extend(TYPE_PTR.to_be_bytes());
    packet.extend(CLASS_IN_UNICAST.to_be_bytes());
    packet
}

fn u16_at(packet: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*packet.get(at)?, *packet.get(at + 1)?]))
}

/// The name starting at `at`, and where the record goes on after it.
fn name(packet: &[u8], mut at: usize) -> Option<(String, usize)> {
    let mut labels: Vec<&str> = Vec::new();
    let mut after = None;
    let mut pointers = 0;
    loop {
        let len = *packet.get(at)?;
        if len & POINTER == POINTER {
            after.get_or_insert(at + 2);
            pointers += 1;
            if pointers > MAX_POINTERS {
                return None;
            }
            at = usize::from(u16_at(packet, at)? & 0x3FFF);
        } else if len == 0 {
            return Some((labels.join("."), after.unwrap_or(at + 1)));
        } else {
            labels.push(std::str::from_utf8(packet.get(at + 1..at + 1 + usize::from(len))?).ok()?);
            at += 1 + usize::from(len);
        }
    }
}

/// The port of the first SRV record for a Companion service instance in a DNS response.
fn srv_port(packet: &[u8]) -> Option<u16> {
    let questions = u16_at(packet, 4)?;
    let records = u16_at(packet, 6)? as usize + u16_at(packet, 8)? as usize + u16_at(packet, 10)? as usize;
    let mut at = HEADER_LEN;
    for _ in 0..questions {
        at = name(packet, at)?.1 + 4;
    }
    for _ in 0..records {
        let (owner, after) = name(packet, at)?;
        let record_type = u16_at(packet, after)?;
        let data_len = usize::from(u16_at(packet, after + 8)?);
        let data = after + 10;
        if record_type == TYPE_SRV && owner.to_ascii_lowercase().ends_with(SERVICE) {
            return u16_at(packet, data + 4);
        }
        at = data + data_len;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const INSTANCE: &str = "Living Room";

    fn labels(out: &mut Vec<u8>, dotted: &str) {
        for label in dotted.split('.') {
            out.push(label.len() as u8);
            out.extend(label.as_bytes());
        }
    }

    /// A response shaped like an Apple TV's: the question echoed, a PTR answer, then SRV and TXT as additional
    /// records, their names compressed back onto the question's.
    fn response(port: u16) -> Vec<u8> {
        let mut p = vec![0x35, 0xFF, 0x84, 0x00, 0, 1, 0, 1, 0, 0, 0, 2];
        let service_at = p.len() as u8;
        labels(&mut p, SERVICE);
        p.push(0);
        p.extend([0, 12, 0x80, 0x01]);
        let instance = |p: &mut Vec<u8>| {
            p.push(INSTANCE.len() as u8);
            p.extend(INSTANCE.as_bytes());
            p.extend([POINTER, service_at]);
        };
        p.extend([POINTER, service_at, 0, 12, 0, 1, 0, 0, 0x11, 0x94]);
        p.extend(((INSTANCE.len() + 3) as u16).to_be_bytes());
        instance(&mut p);
        instance(&mut p);
        p.extend([0, 16, 0x80, 0x01, 0, 0, 0x11, 0x94, 0, 8, 7]);
        p.extend(b"rpVr=1.");
        instance(&mut p);
        p.extend([0, 33, 0x80, 0x01, 0, 0, 0, 120, 0, 15, 0, 0, 0, 0]);
        p.extend(port.to_be_bytes());
        p.extend([6]);
        p.extend(b"tv-box");
        p.extend([POINTER, service_at + 21]);
        p
    }

    #[test]
    fn the_question_is_one_unicast_ptr_query() {
        let q = query();
        assert_eq!(q[..HEADER_LEN], [0x35, 0xFF, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(name(&q, HEADER_LEN).unwrap().0, SERVICE);
        assert_eq!(q[q.len() - 4..], [0, 12, 0x80, 0x01]);
    }

    #[test]
    fn the_port_is_read_from_the_srv_record() {
        assert_eq!(srv_port(&response(49153)), Some(49153));
    }

    #[test]
    fn other_packets_give_no_port() {
        assert_eq!(srv_port(&query()), None);
        assert_eq!(srv_port(&[]), None);
        let mut cut = response(49153);
        cut.truncate(cut.len() - 12);
        assert_eq!(srv_port(&cut), None);
        let mut looped = vec![0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 0];
        looped.extend([POINTER, HEADER_LEN as u8]);
        assert_eq!(srv_port(&looped), None, "a name pointing at itself ends");
    }

    #[tokio::test]
    async fn a_tv_that_answers_is_asked_and_one_that_does_not_is_not_found() {
        let tv = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let dns_port = tv.local_addr().unwrap().port();
        tokio::spawn(async move {
            let mut packet = [0u8; 512];
            let (len, from) = tv.recv_from(&mut packet).await.unwrap();
            assert_eq!(packet[..len], query()[..]);
            tv.send_to(&response(50123), from).await.unwrap();
        });
        assert_eq!(lookup("127.0.0.1", dns_port).await.unwrap(), 50123);

        let silent = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let closed_port = silent.local_addr().unwrap().port();
        drop(silent);
        assert!(matches!(lookup("127.0.0.1", closed_port).await, Err(Error::NotFound)));
    }
}
