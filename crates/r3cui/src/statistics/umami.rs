//! The statistics server: Umami, at the same server and website as r3cui's site. The only file that knows its request;
//! another backend is another `Backend` in its place.
//! <https://docs.umami.is/docs/api/sending-stats>

use super::event::{Event, Name};
use super::Backend;
use serde_json::{json, Map, Value};
use std::time::Duration;

/// Umami's `/api/send`, renamed on this server as its tracker script (`getinfo.js`) has it.
pub(crate) const ENDPOINT: &str = "https://stats.omnosoftware.com/api/getinfo";
/// The app's own website on the server, apart from the site's pages.
const WEBSITE: &str = "40f3a54a-4d26-48a9-aaea-9bf12f9ef426";
/// The domain the app's website is set up with on the server; no real host.
pub(crate) const HOSTNAME: &str = "r3cui.local";
pub(crate) const PATH: &str = "/remote";
/// Umami drops a request whose user agent its bot check (isbot) flags, without saying so: a bare `r3cui/0.4.0` is
/// one, this is not. No version in it: Umami hashes the user agent into its visitor, and an update would make a new one.
pub(crate) const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux aarch64) r3cui";
const TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) fn name(name: Name) -> &'static str {
    match name {
        Name::Active => "r3cui-active",
    }
}

/// The request's JSON. `id` is Umami's distinct id, which keeps two remotes behind one home connection apart.
pub(crate) fn body(event: &Event, install: &str) -> Value {
    let data: Map<String, Value> = event.properties().into_iter().map(|(k, v)| (k.to_string(), Value::from(v))).collect();
    json!({
        "type": "event",
        "payload": {
            "website": WEBSITE,
            "hostname": HOSTNAME,
            "url": PATH,
            "name": name(event.name),
            "id": install,
            "data": data,
        },
    })
}

pub(crate) struct Umami {
    pub(crate) endpoint: String,
}

impl Backend for Umami {
    fn body(&self, event: &Event, install: &str) -> String {
        body(event, install).to_string()
    }

    fn post(&self, body: &str) -> Result<(), String> {
        ureq::post(&self.endpoint)
            .set("User-Agent", USER_AGENT)
            .set("Content-Type", "application/json")
            .timeout(TIMEOUT)
            .send_string(body)
            .map(drop)
            .map_err(|e| match e {
                ureq::Error::Status(status, _) => format!("refused ({status})"),
                ureq::Error::Transport(t) => t.kind().to_string(),
            })
    }
}
