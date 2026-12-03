//! A stand-in Android TV for the desktop UI:
//! `cargo run -p androidtv --features testing --example fake-androidtv [cast port] [poster address]`.
//! It listens on 127.0.0.1 and prints the pairing code whenever a client starts pairing. Its Cast receiver (port
//! 8009 unless another is given) says it is playing a film, with the poster at the address if one is given.

use androidtv::cast::CAST_PORT;
use androidtv::testing::{FakeCasting, FakeOptions, FakeTv};
use androidtv::{PAIRING_PORT, REMOTE_PORT};

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let cast_port = args.next().and_then(|port| port.parse().ok()).unwrap_or(CAST_PORT);
    let image = args.next().unwrap_or_default();
    let tv = FakeTv::start_with(FakeOptions { remote_addr: format!("127.0.0.1:{REMOTE_PORT}"), pairing_addr: format!("127.0.0.1:{PAIRING_PORT}"), cast_addr: format!("127.0.0.1:{cast_port}"), ..FakeOptions::default() }).await;
    tv.set_app("com.google.android.youtube.tv");
    tv.cast(FakeCasting { app: "YouTube".into(), title: "Big Buck Bunny".into(), subtitle: "Blender Foundation".into(), image, total_seconds: 596.0, position_seconds: 60.0, paused: false });
    println!("FakeTv on 127.0.0.1 (remote {REMOTE_PORT}, pairing {PAIRING_PORT}, cast {cast_port})");
    let mut code = tv.code();
    let mut seeks = 0;
    let mut poll = tokio::time::interval(std::time::Duration::from_millis(100));
    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => return,
            changed = code.changed() => {
                if changed.is_err() {
                    return;
                }
                if let Some(code) = code.borrow().as_deref() {
                    println!("pairing code: {code}");
                }
            }
            _ = poll.tick() => {
                let all = tv.seeks();
                all[seeks..].iter().for_each(|to| println!("seek to {to}"));
                seeks = all.len();
            }
        }
    }
}
