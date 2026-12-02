//! Follow a paired Apple TV: `cargo run -p appletv --example appletv-watch -- <address[:port]> [credentials file] [key]`.
//! Prints the state as it changes; with a key (up, down, left, right, ok, menu, home, playpause, next, previous,
//! sleep, wake) it presses that key once the TV is ready.

use appletv::{connect, AppleTvHandle, Credentials, HidCommand, Link, MediaCommand};

const DEFAULT_FILE: &str = "appletv-credentials.txt";

fn press(tv: &AppleTvHandle, name: &str) -> Option<appletv::Result<()>> {
    Some(match name {
        "up" => tv.press(HidCommand::Up),
        "down" => tv.press(HidCommand::Down),
        "left" => tv.press(HidCommand::Left),
        "right" => tv.press(HidCommand::Right),
        "ok" => tv.press(HidCommand::Select),
        "menu" => tv.press(HidCommand::Menu),
        "home" => tv.press(HidCommand::Home),
        "playpause" => tv.press(HidCommand::PlayPause),
        "sleep" => tv.press(HidCommand::Sleep),
        "wake" => tv.press(HidCommand::Wake),
        "next" => tv.media(MediaCommand::NextTrack),
        "previous" => tv.media(MediaCommand::PreviousTrack),
        _ => return None,
    })
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::from_default_env()).init();
    let mut args = std::env::args().skip(1);
    let address = args.next().ok_or("usage: appletv-watch <address[:port]> [credentials file] [key]")?;
    let file = args.next().unwrap_or_else(|| DEFAULT_FILE.into());
    let mut key = args.next();

    let credentials: Credentials = std::fs::read_to_string(&file)?.parse()?;
    let tv = connect(address.as_str(), &credentials);
    let mut state = tv.watch();
    loop {
        println!("{:?}", *state.borrow_and_update());
        if tv.state().link == Link::Up {
            if let Some(name) = key.take() {
                press(&tv, &name).ok_or(format!("unknown key {name}"))??;
                println!("pressed {name}");
            }
        }
        tokio::select! {
            _ = tokio::signal::ctrl_c() => return Ok(()),
            changed = state.changed() => changed?,
        }
    }
}
