//! A stand-in Apple TV for the desktop UI: `cargo run -p appletv --features testing --example fake-appletv [port]`.
//! It listens on 127.0.0.1 (give the app the address `127.0.0.1:49153`: a real TV is asked for its port, this one
//! is not) and prints the pairing code whenever a client starts pairing, and each button as it is pressed.

use appletv::testing::{FakeAppleTv, FakeOptions};
use std::time::Duration;

const DEFAULT_PORT: u16 = 49153;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::from_default_env()).init();
    let port = std::env::args().nth(1).and_then(|p| p.parse().ok()).unwrap_or(DEFAULT_PORT);
    let tv = FakeAppleTv::start_with(FakeOptions { addr: format!("127.0.0.1:{port}"), ..FakeOptions::default() }).await;
    println!("FakeAppleTv on 127.0.0.1:{port}");
    let mut code = tv.code();
    let mut seen = (0, 0, 0, tv.attention());
    let mut poll = tokio::time::interval(Duration::from_millis(100));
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
                let (presses, media, launches) = (tv.presses(), tv.media(), tv.launches());
                presses[seen.0..].iter().for_each(|p| println!("pressed {p:?}"));
                media[seen.1..].iter().for_each(|m| println!("media {m:?}"));
                launches[seen.2..].iter().for_each(|l| println!("launched {l}"));
                if tv.attention() != seen.3 {
                    println!("now {:?}", tv.attention());
                }
                seen = (presses.len(), media.len(), launches.len(), tv.attention());
            }
        }
    }
}
