//! SNTP (RFC 4330): one question to a time server, and how far this machine's clock is from its answer.

use std::net::SocketAddr;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::net::UdpSocket;

pub(crate) const PORT: u16 = 123;
const TIMEOUT: Duration = Duration::from_secs(5);
const PACKET: usize = 48;
/// Seconds from 1900, where NTP counts from, to 1970.
const UNIX_TO_NTP: u64 = 2_208_988_800;
const VERSION: u8 = 4;
const MODE_CLIENT: u8 = 3;
const MODE_SERVER: u8 = 4;

/// How many milliseconds `server` (`host`, `host:port` or `[v6]:port`) says this machine's clock is behind.
pub(crate) async fn offset_ms(server: &str) -> Result<i64, String> {
    let addr = resolve(server).await?;
    let local: SocketAddr = if addr.is_ipv6() { "[::]:0" } else { "0.0.0.0:0" }.parse().expect("an unspecified address");
    let socket = UdpSocket::bind(local).await.map_err(|e| e.to_string())?;
    socket.connect(addr).await.map_err(|e| e.to_string())?;
    let sent = timestamp(SystemTime::now());
    socket.send(&request(sent)).await.map_err(|e| e.to_string())?;
    let mut reply = [0u8; PACKET];
    let n = tokio::time::timeout(TIMEOUT, socket.recv(&mut reply)).await.map_err(|_| format!("{server} did not answer"))?.map_err(|e| e.to_string())?;
    read(&reply[..n], sent, timestamp(SystemTime::now()))
}

async fn resolve(server: &str) -> Result<SocketAddr, String> {
    let server = server.trim();
    if let Ok(addr) = server.parse::<SocketAddr>() {
        return Ok(addr);
    }
    let found = match server.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') => tokio::net::lookup_host((host, port.parse::<u16>().map_err(|_| format!("{port} is not a port"))?)).await,
        _ => tokio::net::lookup_host((server.trim_matches(['[', ']']), PORT)).await,
    };
    found.map_err(|e| format!("{server}: {e}"))?.next().ok_or_else(|| format!("{server} has no address"))
}

/// NTP's 32.32 fixed point: seconds since 1900, and the fraction of one.
fn timestamp(t: SystemTime) -> u64 {
    let since = t.duration_since(UNIX_EPOCH).unwrap_or_default();
    ((since.as_secs() + UNIX_TO_NTP) << 32) | ((u64::from(since.subsec_nanos()) << 32) / 1_000_000_000)
}

fn millis(ts: u64) -> i128 {
    i128::from(ts >> 32) * 1000 + ((i128::from(ts & 0xFFFF_FFFF) * 1000 + (1 << 31)) >> 32)
}

fn request(sent: u64) -> [u8; PACKET] {
    let mut p = [0u8; PACKET];
    p[0] = (VERSION << 3) | MODE_CLIENT;
    // The server copies this into its answer, which is how its answer is told from a stray one.
    p[40..48].copy_from_slice(&sent.to_be_bytes());
    p
}

/// The offset an answer gives, `sent` and `got` being this machine's clock as the question left and the answer came.
fn read(reply: &[u8], sent: u64, got: u64) -> Result<i64, String> {
    if reply.len() < PACKET {
        return Err("a short answer".into());
    }
    let word = |at: usize| u64::from_be_bytes(reply[at..at + 8].try_into().expect("eight bytes"));
    if reply[0] & 0x7 != MODE_SERVER {
        return Err("not a server's answer".into());
    }
    // Stratum 0 is a refusal ("kiss of death"), and an unsynchronised server (leap indicator 3) knows no better.
    if reply[1] == 0 || reply[0] >> 6 == 3 {
        return Err("the server has no time to give".into());
    }
    if word(24) != sent {
        return Err("an answer to another question".into());
    }
    let (t1, t2, t3, t4) = (millis(sent), millis(word(32)), millis(word(40)), millis(got));
    i64::try_from(((t2 - t1) + (t3 - t4)) / 2).map_err(|_| "an impossible time".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(asked: &[u8], received: u64, transmitted: u64) -> [u8; PACKET] {
        let mut p = [0u8; PACKET];
        p[0] = (VERSION << 3) | MODE_SERVER;
        p[1] = 2;
        p[24..32].copy_from_slice(&asked[40..48]);
        p[32..40].copy_from_slice(&received.to_be_bytes());
        p[40..48].copy_from_slice(&transmitted.to_be_bytes());
        p
    }

    fn at(ms: u64) -> u64 {
        timestamp(UNIX_EPOCH + Duration::from_millis(ms))
    }

    #[test]
    fn the_offset_is_the_middle_of_the_round_trip() {
        let sent = at(1_000_000);
        // The server is 90 s ahead, and each way takes 10 ms.
        let reply = answer(&request(sent), at(1_090_010), at(1_090_011));
        assert_eq!(read(&reply, sent, at(1_000_021)), Ok(90_000));
        let reply = answer(&request(sent), at(940_010), at(940_010));
        assert_eq!(read(&reply, sent, at(1_000_020)), Ok(-60_000), "a clock ahead is a negative offset");
    }

    #[test]
    fn a_stray_refused_or_short_answer_is_not_believed() {
        let sent = at(5_000);
        let mut stray = answer(&request(at(4_000)), at(5_000), at(5_000));
        assert!(read(&stray, sent, at(5_001)).is_err(), "it answers another question");
        stray = answer(&request(sent), at(5_000), at(5_000));
        stray[1] = 0;
        assert!(read(&stray, sent, at(5_001)).is_err(), "kiss of death");
        assert!(read(&stray[..40], sent, at(5_001)).is_err());
        let mut client = answer(&request(sent), at(5_000), at(5_000));
        client[0] = (VERSION << 3) | MODE_CLIENT;
        assert!(read(&client, sent, at(5_001)).is_err());
    }

    #[test]
    fn timestamps_keep_milliseconds() {
        assert_eq!(millis(at(1_234_567)), (1_234_567 + i128::from(UNIX_TO_NTP) * 1000));
    }

    #[tokio::test]
    async fn a_server_on_another_port_is_asked_and_believed() {
        let server = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let addr = server.local_addr().unwrap();
        tokio::spawn(async move {
            let mut asked = [0u8; PACKET];
            let (_, from) = server.recv_from(&mut asked).await.unwrap();
            let ahead = timestamp(SystemTime::now() + Duration::from_secs(3600));
            server.send_to(&answer(&asked, ahead, ahead), from).await.unwrap();
        });
        let offset = offset_ms(&addr.to_string()).await.unwrap();
        assert!((3_599_000..=3_601_000).contains(&offset), "{offset}");
    }

    #[tokio::test]
    async fn a_server_is_a_host_with_or_without_its_port() {
        assert_eq!(resolve("localhost:4123").await.unwrap().port(), 4123);
        assert_eq!(resolve("localhost").await.unwrap().port(), PORT);
        assert_eq!(resolve("[::1]:9").await.unwrap(), "[::1]:9".parse().unwrap());
        assert!(resolve("localhost:ntp").await.unwrap_err().contains("not a port"));
    }
}
