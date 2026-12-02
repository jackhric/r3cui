//! A stand-in Apple TV for the desktop UI:
//! `cargo run -p appletv --features testing --example fake-appletv [port] [poster image]`.
//! It listens on 127.0.0.1 (give the app the address `127.0.0.1:49153`: a real TV is asked for its port, this one
//! is not) and prints the pairing code whenever a client starts pairing, and each button as it is pressed. It is
//! playing a film, with the image as its poster if one is given; play/pause pauses it.

use appletv::testing::{FakeAppleTv, FakeOptions, FakePlaying};
use appletv::HidCommand;
use std::time::Duration;

const DEFAULT_PORT: u16 = 49153;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::from_default_env()).init();
    let port = std::env::args().nth(1).and_then(|p| p.parse().ok()).unwrap_or(DEFAULT_PORT);
    let tv = FakeAppleTv::start_with(FakeOptions { addr: format!("127.0.0.1:{port}"), ..FakeOptions::default() }).await;
    println!("FakeAppleTv on 127.0.0.1:{port}");
    let artwork = std::env::args().nth(2).map(|path| std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}")));
    tv.play(FakePlaying { title: "Big Buck Bunny".into(), app: "com.apple.TVWatchList".into(), total_seconds: 596.0, position_seconds: 60.0, paused: false, artwork });
    let mut paused = false;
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
                for press in &presses[seen.0..] {
                    println!("pressed {press:?}");
                    if *press == HidCommand::PlayPause {
                        paused = !paused;
                        tv.set_paused(paused);
                    }
                }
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
