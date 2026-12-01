//! Pair with an Apple TV: `cargo run -p appletv --example appletv-pair -- <address[:port]> [credentials file]`.
//! Type the code the TV shows; the credentials are saved for `appletv-watch`, as pyatv's credentials string.

use appletv::pair;
use std::io::{BufRead, Write};

const CLIENT_NAME: &str = "r3cui";
const DEFAULT_FILE: &str = "appletv-credentials.txt";

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::from_default_env()).init();
    let mut args = std::env::args().skip(1);
    let address = args.next().ok_or("usage: appletv-pair <address[:port]> [credentials file]")?;
    let file = args.next().unwrap_or_else(|| DEFAULT_FILE.into());

    let mut pairing = pair(address.as_str(), CLIENT_NAME).await?;
    let credentials = loop {
        print!("code shown on the TV: ");
        std::io::stdout().flush()?;
        let mut code = String::new();
        if std::io::stdin().lock().read_line(&mut code)? == 0 {
            return Err("no code given".into());
        }
        match pairing.finish(&code).await {
            Ok(credentials) => break credentials,
            Err(appletv::Error::WrongCode | appletv::Error::InvalidCode) => println!("that code does not match, try the one shown now"),
            Err(e) => return Err(e.into()),
        }
    };
    std::fs::write(&file, format!("{credentials}\n"))?;
    println!("paired; credentials saved to {file}");
    Ok(())
}
