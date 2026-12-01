//! Sharing the logs for debugging: r3cui's and the bridge's, and the core's warnings when asked, read from the core's
//! log, with what could point at a home taken out, and put on dpaste.org for a week. The System page shows the link as
//! a QR code. Whoever has the link can read the paste, so what is taken out errs wide.

use crate::app::software::Access;
use crate::coreapi::{Core, GetVersion};
use crate::remote::rest::{Rest, RestError};
use crate::remote::selfupdate::{current_version, COMMIT};
use crate::remote::software::{grant, rest, revoke};
use regex::{Captures, Regex};
use std::sync::LazyLock;
use std::time::Duration;

const LOGS_PATH: &str = "/api/system/logs";
/// r3cui and the r3cui bridge, as the core names their services.
const OURS: &str = "custom-ui,custom-intg-r3cui_bridge";
const CORE: &str = "core";
/// syslog priorities: r3cui's info and up, the core's warnings and up.
const INFO: u8 = 6;
const WARNING: u8 = 4;
const OUR_LINES: u32 = 3000;
const CORE_LINES: u32 = 500;
/// The newest of it, when there is more; dpaste.org takes far larger.
const MOST: usize = 512 << 10;

const PASTE_URL: &str = "https://dpaste.org/api/";
pub(crate) const PASTE_SITE: &str = "https://dpaste.org/";
const WEEK: &str = "604800";
const USER_AGENT: &str = "r3cui";
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(30);

pub(crate) async fn share(core: &Core, access: Access, with_core: bool) -> Result<String, String> {
    let about = match core.call(&GetVersion {}).await {
        Ok(v) => format!("r3cui {} ({COMMIT}) · {} firmware {}", current_version(), v.model, v.os),
        Err(_) => format!("r3cui {} ({COMMIT})", current_version()),
    };
    grant(core, &access).await?;
    let rest = rest(&access);
    let read = tokio::task::spawn_blocking(move || read(&rest, with_core)).await.map_err(|e| e.to_string());
    revoke(core, &access).await;
    let logs = read?.map_err(|e| format!("Could not read the logs: {e}"))?;
    let paste = format!("{about}\nAddresses, logins and keys are taken out.\n\n{}", redact(&logs));
    tokio::task::spawn_blocking(move || upload(&paste)).await.map_err(|e| e.to_string())?
}

fn read(rest: &Rest, with_core: bool) -> Result<String, RestError> {
    let mut out = section("r3cui and the r3cui bridge", &rest.get_text(&query(OURS, INFO, OUR_LINES))?);
    if with_core {
        out += "\n";
        out += &section("The remote's core, warnings and errors", &rest.get_text(&query(CORE, WARNING, CORE_LINES))?);
    }
    Ok(out)
}

fn query(services: &str, priority: u8, lines: u32) -> String {
    format!("{LOGS_PATH}?s={services}&p={priority}&limit={lines}")
}

/// The core gives the newest first; a log reads oldest first. r3cui's own time and level, which the core's line
/// repeats, go.
fn section(title: &str, newest_first: &str) -> String {
    static REPEATED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\t\d{4}-\d\d-\d\dT[\d:.]+Z\s+[A-Z]+\s+").unwrap());
    let mut lines: Vec<String> = newest_first.lines().map(|l| REPEATED.replace(l, "\t").into_owned()).collect();
    let mut size = 0;
    lines.retain(|l| {
        size += l.len() + 1;
        size <= MOST
    });
    lines.reverse();
    format!("== {title} ==\n{}\n", lines.join("\n"))
}

/// A pattern, and what each match becomes.
type Rule = (Regex, fn(&Captures) -> String);

pub(crate) fn redact(text: &str) -> String {
    static RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| {
        let rule = |pattern: &str, with: fn(&Captures) -> String| -> Rule { (Regex::new(pattern).unwrap(), with) };
        vec![
            rule(r"(?i)\b([a-z][a-z0-9+.-]*://)[^/\s:@]+:[^/\s@]+@", |c| format!("{}[login]@", &c[1])),
            rule(r"(?i)\b(bearer|basic)\s+[A-Za-z0-9._~+/=-]+", |c| format!("{} [removed]", &c[1])),
            rule(r#"(?i)\b(authorization|token|access_token|password|passwd|passphrase|psk|pin|secret|api[_-]?key)\b(["']?\s*[:=]\s*)("[^"]*"|'[^']*'|[^\s,;}]+)"#, |c| format!("{}{}[removed]", &c[1], &c[2])),
            rule(r"[\w.+-]+@[\w-]+(\.[\w-]+)+", |_| "[email]".into()),
            rule(r"\b[0-9A-Fa-f]{2}([:-][0-9A-Fa-f]{2}){5}\b", |_| "[mac]".into()),
            rule(r"\b(\d{1,3}\.){3}\d{1,3}\b", |c| if c[0].starts_with("127.") { c[0].to_string() } else { "[ip]".into() }),
            // IPv6: a digit, and a hex letter or a `::`, tell it from a time of day and from a path like `abc::fed`.
            rule(r"\b[0-9A-Fa-f]{0,4}(:[0-9A-Fa-f]{0,4}){2,7}\b", |c| {
                let s = &c[0];
                let digit = s.chars().any(|ch| ch.is_ascii_digit());
                if digit && (s.contains("::") || s.chars().any(|ch| ch.is_ascii_alphabetic())) { "[ip]".into() } else { s.to_string() }
            }),
            rule(r"(?i)\b[\w-]+\.(local|lan|home|internal)\b", |c| format!("[host].{}", &c[1])),
            // A key or token: a long run in mixed case with digits, or all hex. r3cui's own names are lower case.
            rule(r"[A-Za-z0-9_+/=-]{32,}", |c| {
                let s = &c[0];
                let has = |f: fn(&char) -> bool| s.chars().any(|ch| f(&ch));
                let mixed = has(char::is_ascii_uppercase) && has(char::is_ascii_lowercase) && has(char::is_ascii_digit);
                if mixed || s.chars().all(|ch| ch.is_ascii_hexdigit()) { "[key]".into() } else { s.to_string() }
            }),
        ]
    });
    RULES.iter().fold(text.to_string(), |text, (pattern, with)| pattern.replace_all(&text, |c: &Captures| with(c)).into_owned())
}

/// Returns the paste's link.
fn upload(text: &str) -> Result<String, String> {
    let fields = [("content", text), ("format", "url"), ("expires", WEEK), ("lexer", "_text"), ("title", "r3cui logs")];
    let answer = ureq::post(PASTE_URL)
        .set("User-Agent", USER_AGENT)
        .timeout(UPLOAD_TIMEOUT)
        .send_form(&fields)
        .map_err(|e| match e {
            ureq::Error::Status(status, _) => format!("dpaste.org refused the logs ({status})"),
            ureq::Error::Transport(_) => "Could not reach dpaste.org. Is the remote online?".to_string(),
        })?;
    let link = answer.into_string().map_err(|e| e.to_string())?.trim().to_string();
    if link.starts_with(PASTE_SITE) { Ok(link) } else { Err(format!("dpaste.org answered unexpectedly: {link:.80}")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_could_point_at_a_home_is_taken_out() {
        let cases = [
            ("kodi at http://kodi:hunter2@10.0.10.5:8080/jsonrpc", "kodi at http://[login]@[ip]:8080/jsonrpc"),
            ("core authenticated at ws://127.0.0.1:8080/ws", "core authenticated at ws://127.0.0.1:8080/ws"),
            ("remote FC:84:A7:67:0D:6C on fe80::1c2b:3ff", "remote [mac] on [ip]"),
            ("Remote3-670d6c.local answered", "[host].local answered"),
            ("token=eyJhbGciOiJIUzI1NiJ9abc123 sent", "token=[removed] sent"),
            (r#"{"password": "wifi pass", "ssid": "Home"}"#, r#"{"password": [removed], "ssid": "Home"}"#),
            ("Authorization: Bearer abc.def-ghi", "Authorization: [removed] [removed]"),
            ("digest 9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08", "digest [key]"),
            ("key aGVsbG8gd29ybGQgaGVsbG8gd29ybGQxMjM0NTY3OA== here", "key [key] here"),
            ("from jack@example.com", "from [email]"),
        ];
        for (raw, shared) in cases {
            assert_eq!(redact(raw), shared, "{raw}");
        }
    }

    #[test]
    fn times_versions_and_names_stay() {
        for kept in [
            "2026-12-01 00:28:51.053528 +00:00\tcustom-ui\tINFO\tpower mode mode=Idle",
            "r3cui 0.3.1 (e00c8cf) · UCR3 firmware 2.8.4",
            "remote_ui::remote::voicesetup: the_bridge_carries_r3cuis_version_and_nothing_else_here",
            "joining Living Room could not start",
            "the spinner pins nothing",
            "kodi::cache::fed at 00:28:51.053528 +00:00",
        ] {
            assert_eq!(redact(kept), kept);
        }
    }

    #[test]
    fn a_section_reads_oldest_first_without_r3cuis_repeated_time() {
        let core = "2026-12-01 00:28:51.05 +00:00\tcustom-ui\tINFO\t2026-12-01T00:28:51.049389Z  INFO remote_ui::system: idle\n\
                    2026-12-01 00:28:20.20 +00:00\tcustom-ui\tINFO\t2026-12-01T00:28:20.208971Z  WARN remote_ui::system: normal";
        assert_eq!(
            section("r3cui", core),
            "== r3cui ==\n2026-12-01 00:28:20.20 +00:00\tcustom-ui\tINFO\tremote_ui::system: normal\n\
             2026-12-01 00:28:51.05 +00:00\tcustom-ui\tINFO\tremote_ui::system: idle\n"
        );
    }
}
