use super::event::{Event, Problem};
use super::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::time::Duration;

const VERSION: &str = "0.4.0";
const KNOWN: &[&str] = &["homeassistant", "kodi", "androidtv", "appletv"];
const DAY: i64 = 20_500;

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("r3cui-statistics-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn sent(jobs: &Receiver<Job>) -> Vec<Event> {
    jobs.try_iter().map(|j| j.event).collect()
}

/// A day's use: awake and online long enough for `active`.
fn use_for_a_while(s: &Statistics, day: i64) {
    let t = Instant::now();
    s.tick(t, day, true, true, &[]);
    s.tick(t + gate::SETTLE, day, true, true, &[]);
}

/// Turned on, with today's `active` already gone.
fn already_counted_today(s: &Statistics) {
    let mut state = s.state();
    state.consent = Some(Consent { id: "0".repeat(32), active_day: Some(DAY) });
    state.gate = Gate::new(Some(DAY));
}

#[test]
fn only_the_remotes_own_build_sends_and_never_the_demo() {
    assert_eq!(endpoint(true, false, None).as_deref(), Some(umami::ENDPOINT));
    assert_eq!(endpoint(true, true, None), None, "the demo");
    assert_eq!(endpoint(false, false, None), None, "a desktop run");
    assert_eq!(endpoint(false, true, Some("http://127.0.0.1:9/x".into())).as_deref(), Some("http://127.0.0.1:9/x"));
    assert_eq!(endpoint(true, false, Some(umami::ENDPOINT.into())), None, "the test address is a stand-in, never the server");
}

#[test]
fn an_install_from_before_statistics_sends_nothing() {
    let dir = temp("existing");
    std::fs::write(dir.join(crate::app::onboarding::SEEN), "").unwrap();
    crate::app::prefs::Prefs { sound: true, haptics: true }.save(&dir).unwrap();
    let (s, jobs) = Statistics::new(Some(dir.clone()), VERSION, KNOWN.to_vec(), true);
    assert!(!s.enabled());
    use_for_a_while(&s, DAY);
    s.error(DAY, Problem::UpdateFailed, None);
    s.core(Instant::now(), DAY, false);
    assert_eq!(sent(&jobs), []);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn turned_on_it_counts_the_day_and_turned_off_it_stops_and_forgets() {
    let dir = temp("choice");
    let (s, jobs) = Statistics::new(Some(dir.clone()), VERSION, KNOWN.to_vec(), true);
    s.choose(true);
    assert!(dir.join(FILE).exists());
    use_for_a_while(&s, DAY);
    assert_eq!(sent(&jobs), [Event::active(VERSION)]);
    s.error(DAY, Problem::UpdateFailed, Some("192.168.1.20"));
    assert_eq!(sent(&jobs), [Event::error(VERSION, Problem::UpdateFailed, None, KNOWN)]);

    let id = s.state().consent.clone().unwrap().id;
    s.choose(false);
    assert!(!dir.join(FILE).exists(), "the id goes with the choice");
    use_for_a_while(&s, DAY + 1);
    s.error(DAY + 1, Problem::UpdateFailed, None);
    assert_eq!(sent(&jobs), []);

    s.choose(true);
    assert_ne!(s.state().consent.clone().unwrap().id, id, "on again is a new install");
    s.forget();
    assert!(!s.enabled(), "a reset turns it off");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_demo_keeps_no_choice_and_a_run_that_does_not_send_sends_nothing() {
    let (s, jobs) = Statistics::new(None, VERSION, KNOWN.to_vec(), false);
    assert!(!s.enabled());
    s.choose(true);
    use_for_a_while(&s, DAY);
    s.error(DAY, Problem::UpdateFailed, None);
    assert_eq!(sent(&jobs), []);
}

#[test]
fn active_is_sent_once_a_day_and_kept_across_restarts() {
    let dir = temp("daily");
    let (s, jobs) = Statistics::new(Some(dir.clone()), VERSION, KNOWN.to_vec(), true);
    s.choose(true);
    use_for_a_while(&s, DAY);
    let job = jobs.try_recv().unwrap();
    s.active_sent(&job.install, job.day.unwrap());
    use_for_a_while(&s, DAY);
    assert_eq!(sent(&jobs), []);

    let (again, jobs) = Statistics::new(Some(dir.clone()), VERSION, KNOWN.to_vec(), true);
    use_for_a_while(&again, DAY);
    assert_eq!(sent(&jobs), [], "a restart the same day");
    use_for_a_while(&again, DAY + 1);
    assert_eq!(sent(&jobs), [Event::active(VERSION)]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_integration_down_for_a_while_is_reported_once_by_its_type() {
    let (s, jobs) = Statistics::new(None, VERSION, KNOWN.to_vec(), true);
    already_counted_today(&s);
    let t = Instant::now();
    let down = ["kodi".to_string(), "kodi-living-room 192.168.1.20".to_string()];
    for minute in 0..60 {
        s.tick(t + Duration::from_secs(minute * 60), DAY, true, true, &down);
    }
    assert_eq!(sent(&jobs), [Event::error(VERSION, Problem::DriverDown, Some("kodi"), KNOWN)]);
}

#[test]
fn the_outbox_never_grows() {
    let (s, jobs) = Statistics::new(None, VERSION, KNOWN.to_vec(), true);
    already_counted_today(&s);
    for day in DAY..DAY + 20 {
        s.error(day, Problem::UpdateFailed, None);
    }
    assert_eq!(jobs.try_iter().count(), OUTBOX);
}

// What the caller knows (the remote's and a device's address, a PIN, an error's message) is not a field of any event,
// and a value that should be a version or a type id but holds one of them comes out as `custom` or not at all.
#[test]
fn nothing_private_reaches_a_request() {
    let private = ["192.168.1.20", "1234", "Token rejected by http://homeassistant.local:8123", "Living room"];
    let events = [
        Event::active("0.4.0-192.168.1.20"),
        Event::active("1234"),
        Event::error("0.4.0", Problem::DriverDown, Some("http://homeassistant.local:8123"), KNOWN),
        Event::error("0.4.0+1234", Problem::UpdateFailed, Some("Token rejected by http://homeassistant.local:8123"), KNOWN),
        Event::error("0.4.0", Problem::DriverDown, Some("Living room"), KNOWN),
    ];
    for event in events {
        let body = umami::body(&event, LOGGED_ID).to_string();
        for p in private {
            assert!(!body.contains(p), "{p:?} is in {body}");
        }
        let data = &umami::body(&event, LOGGED_ID)["payload"]["data"];
        let keys: Vec<&str> = data.as_object().unwrap().keys().map(String::as_str).collect();
        assert!(keys.iter().all(|k| ["version", "problem", "integration"].contains(k)), "{keys:?}");
    }
}

/// A stand-in server that takes one request and answers it with `status`.
/// The request line, the headers (names in lower case) and the body.
type Request = (String, Vec<(String, String)>, String);

fn fake_server(status: u16) -> (String, std::thread::JoinHandle<Request>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/api/getinfo", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let mut headers = vec![];
        loop {
            let mut h = String::new();
            reader.read_line(&mut h).unwrap();
            let h = h.trim_end();
            if h.is_empty() {
                break;
            }
            let (k, v) = h.split_once(':').unwrap();
            headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
        }
        let length: usize = headers.iter().find(|(k, _)| k == "content-length").unwrap().1.parse().unwrap();
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        let answer = r#"{"cache":"x","sessionId":"s","visitId":"v"}"#;
        write!(&stream, "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len()).unwrap();
        (line.trim_end().to_string(), headers, String::from_utf8(body).unwrap())
    });
    (url, server)
}

#[test]
fn the_request_is_exactly_umamis() {
    let (url, server) = fake_server(200);
    let dir = temp("e2e");
    let (s, jobs) = Statistics::new(Some(dir.clone()), VERSION, KNOWN.to_vec(), true);
    s.choose(true);
    let id = s.state().consent.clone().unwrap().id;
    use_for_a_while(&s, DAY);
    s.deliver(&umami::Umami { endpoint: url }, jobs.try_recv().unwrap());

    let (line, headers, body) = server.join().unwrap();
    assert_eq!(line, "POST /api/getinfo HTTP/1.1");
    let header = |name: &str| headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str());
    assert_eq!(header("user-agent"), Some(umami::USER_AGENT));
    assert_eq!(header("content-type"), Some("application/json"));
    let body: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        body,
        serde_json::json!({
            "type": "event",
            "payload": {
                "website": "8cda325e-240c-4aa8-9b86-25c3cddbda05",
                "hostname": "r3cui-remote",
                "url": "/remote",
                "name": "r3cui-active",
                "id": id,
                "data": { "version": "0.4.0" },
            },
        })
    );
    assert_eq!(Consent::load(&dir).unwrap().active_day, Some(DAY), "the day is kept once it has gone");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_refused_request_does_not_count_the_day_and_waits_to_be_tried_again() {
    let (url, server) = fake_server(500);
    let (s, jobs) = Statistics::new(None, VERSION, KNOWN.to_vec(), true);
    s.choose(true);
    let t = Instant::now();
    s.tick(t, DAY, true, true, &[]);
    s.tick(t + gate::SETTLE, DAY, true, true, &[]);
    s.deliver(&umami::Umami { endpoint: url }, jobs.try_recv().unwrap());
    server.join().unwrap();
    assert_eq!(s.state().consent.clone().unwrap().active_day, None);
    s.tick(t + gate::SETTLE * 2, DAY, true, true, &[]);
    assert_eq!(sent(&jobs), [], "no retry at once");
    s.tick(t + gate::SETTLE + gate::RETRY, DAY, true, true, &[]);
    assert_eq!(sent(&jobs), [Event::active(VERSION)]);
}

/// The site shows what the app sends (`site/src/data/statistics.json`), from the code itself. When an event changes,
/// `R3CUI_WRITE_STATISTICS_EXAMPLE=1 cargo test -p r3cui statistics` writes the file anew.
#[test]
fn the_site_shows_exactly_what_is_sent() {
    const PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../site/src/data/statistics.json");
    const EXAMPLE_ID: &str = "00000000000000000000000000000000";
    let events = [
        Event::active(VERSION),
        Event::error(VERSION, Problem::CoreUnreachable, None, KNOWN),
        Event::error(VERSION, Problem::UpdateFailed, None, KNOWN),
        Event::error(VERSION, Problem::DriverDown, Some("kodi"), KNOWN),
    ];
    let examples: Vec<serde_json::Value> = events
        .iter()
        .map(|e| serde_json::json!({ "event": umami::name(e.name), "problem": e.problem.map(Problem::id), "request": umami::body(e, EXAMPLE_ID) }))
        .collect();
    let file = serde_json::json!({
        "endpoint": umami::ENDPOINT,
        "userAgent": umami::USER_AGENT,
        "problems": ([Problem::CoreUnreachable, Problem::UpdateFailed, Problem::DriverDown].map(Problem::id)),
        "integrations": crate::app::registry::kinds(),
        "examples": examples,
    });
    let text = serde_json::to_string_pretty(&file).unwrap() + "\n";
    if std::env::var_os("R3CUI_WRITE_STATISTICS_EXAMPLE").is_some() {
        std::fs::write(PATH, &text).unwrap();
    }
    assert_eq!(std::fs::read_to_string(PATH).unwrap_or_default(), text, "the site's example is not what the app sends: see this test's comment");
}
