use androidtv::cast::{self, CastHandle, CastMedia};
use androidtv::testing::{FakeCasting, FakeOptions, FakeTv, FAKE_MODEL, FAKE_VENDOR};
use androidtv::{connect, pair, AndroidTvHandle, Credentials, Direction, Error, KeyCode, Link, TvState, Volume};
use std::sync::OnceLock;
use std::time::Duration;

const CLIENT_NAME: &str = "test remote";
const WAIT: Duration = Duration::from_secs(10);

fn credentials() -> Credentials {
    static CREDENTIALS: OnceLock<Credentials> = OnceLock::new();
    CREDENTIALS.get_or_init(|| Credentials::generate().unwrap()).clone()
}

async fn shown_code(tv: &FakeTv) -> String {
    let mut code = tv.code();
    let shown = tokio::time::timeout(WAIT, code.wait_for(Option::is_some)).await.unwrap().unwrap().clone();
    shown.unwrap()
}

async fn paired(tv: &FakeTv) -> Credentials {
    let credentials = credentials();
    let mut pairing = pair(tv.endpoint(), &credentials, CLIENT_NAME).await.unwrap();
    pairing.finish(&shown_code(tv).await).await.unwrap();
    credentials
}

async fn until(handle: &AndroidTvHandle, wanted: impl Fn(&TvState) -> bool) -> TvState {
    let mut state = handle.watch();
    let reached = tokio::time::timeout(WAIT, state.wait_for(|s| wanted(s))).await.expect("the state never got there").unwrap().clone();
    reached
}

async fn eventually(what: &str, mut done: impl FnMut() -> bool) {
    tokio::time::timeout(WAIT, async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("never happened: {what}"));
}

async fn ready(tv: &FakeTv) -> AndroidTvHandle {
    let handle = connect(tv.endpoint(), &paired(tv).await).unwrap();
    until(&handle, |s| s.link == Link::Up).await;
    handle
}

#[tokio::test]
async fn pairing_with_the_right_code_registers_the_client() {
    let tv = FakeTv::start().await;
    assert_eq!(tv.paired_clients(), 0);
    paired(&tv).await;
    assert_eq!(tv.paired_clients(), 1);
}

#[tokio::test]
async fn a_wrong_code_is_refused_and_pairs_nothing() {
    let tv = FakeTv::start().await;
    let mut pairing = pair(tv.endpoint(), &credentials(), CLIENT_NAME).await.unwrap();
    let code = shown_code(&tv).await;
    // The same tail with another first byte, so the code's own check refuses it without asking the TV, which would hang up.
    let wrong = format!("{:02X}{}", u8::from_str_radix(&code[..2], 16).unwrap() ^ 0xff, &code[2..]);
    assert!(matches!(pairing.finish(&wrong).await, Err(Error::WrongCode)));
    assert!(matches!(pairing.finish("zzzzzz").await, Err(Error::InvalidCode)));
    assert_eq!(tv.paired_clients(), 0);
    pairing.finish(&code).await.unwrap();
    assert_eq!(tv.paired_clients(), 1);
}

#[tokio::test]
async fn keys_and_launches_reach_the_tv() {
    let tv = FakeTv::start().await;
    let handle = ready(&tv).await;
    handle.send_key(KeyCode::DpadCenter, Direction::StartLong).unwrap();
    handle.send_key(KeyCode::DpadCenter, Direction::EndLong).unwrap();
    handle.press(KeyCode::MediaPlayPause).unwrap();
    handle.launch("https://www.youtube.com").unwrap();
    eventually("the keys", || tv.keys().len() == 3 && tv.launches().len() == 1).await;
    assert_eq!(tv.keys(), [(KeyCode::DpadCenter, Direction::StartLong), (KeyCode::DpadCenter, Direction::EndLong), (KeyCode::MediaPlayPause, Direction::Short)]);
    assert_eq!(tv.launches(), ["https://www.youtube.com"]);
}

#[tokio::test]
async fn the_tv_state_arrives_and_follows_changes() {
    let tv = FakeTv::start().await;
    let handle = ready(&tv).await;
    let state = until(&handle, |s| s.current_app.is_some() && s.volume.is_some()).await;
    assert!(state.on);
    assert_eq!(state.model.as_deref(), Some(format!("{FAKE_VENDOR} {FAKE_MODEL}").as_str()));
    assert_eq!(state.current_app.as_deref(), Some("com.fake.launcher"));

    tv.set_on(false);
    tv.set_app("com.fake.player");
    let volume = Volume { level: 42, max: 100, muted: true };
    tv.set_volume(volume);
    let state = until(&handle, |s| !s.on && s.current_app.as_deref() == Some("com.fake.player") && s.volume == Some(volume)).await;
    assert_eq!(state.link, Link::Up);
}

#[tokio::test]
async fn pings_are_answered() {
    let tv = FakeTv::start_with(FakeOptions { ping_every: Duration::from_millis(30), ..FakeOptions::default() }).await;
    let _handle = ready(&tv).await;
    eventually("three pongs", || tv.pings_answered() >= 3).await;
}

#[tokio::test]
async fn it_reconnects_after_the_tv_drops_it() {
    let tv = FakeTv::start().await;
    let handle = ready(&tv).await;
    assert_eq!(tv.accepted(), 1);
    tv.kick();
    until(&handle, |s| s.link == Link::Down).await;
    assert!(matches!(handle.press(KeyCode::Home), Err(Error::NotConnected)));
    until(&handle, |s| s.link == Link::Up && s.current_app.is_some()).await;
    assert_eq!(tv.accepted(), 2);
    handle.press(KeyCode::Home).unwrap();
    eventually("the key after reconnecting", || tv.keys() == [(KeyCode::Home, Direction::Short)]).await;
}

#[tokio::test]
async fn a_tv_that_forgot_us_reports_that_pairing_is_needed() {
    let tv = FakeTv::start().await;
    let handle = ready(&tv).await;
    tv.forget_clients();
    until(&handle, |s| s.link == Link::NotPaired).await;
}

#[tokio::test]
async fn an_unreachable_tv_is_not_connected() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let endpoint = androidtv::Endpoint::new("127.0.0.1").with_ports(port, port);
    let handle = connect(endpoint, &credentials()).unwrap();
    until(&handle, |s| s.link == Link::Down).await;
    assert!(matches!(handle.press(KeyCode::Home), Err(Error::NotConnected)));
}

fn film() -> FakeCasting {
    FakeCasting { app: "YouTube".into(), title: "Big Buck Bunny".into(), subtitle: String::new(), image: "https://img.test/bunny.jpg".into(), total_seconds: 596.0, position_seconds: 12.5, paused: false }
}

async fn cast_until(handle: &CastHandle, wanted: impl Fn(&Option<CastMedia>) -> bool) -> Option<CastMedia> {
    let mut media = handle.watch();
    let reached = tokio::time::timeout(WAIT, media.wait_for(|m| wanted(m))).await.expect("the receiver never said so").unwrap().clone();
    reached
}

#[tokio::test]
async fn the_cast_receiver_tells_what_is_playing_and_follows_it() {
    let tv = FakeTv::start().await;
    tv.cast(film());
    let handle = cast::follow(tv.endpoint());
    assert_eq!(handle.media(), None);
    handle.set_wanted(true);
    let playing = cast_until(&handle, Option::is_some).await.unwrap();
    assert_eq!((playing.title.as_str(), playing.subtitle.as_str(), playing.paused), ("Big Buck Bunny", "YouTube", false), "with no line of its own, the app's name goes under the title");
    assert_eq!((playing.position, playing.total, playing.image.as_str()), (Duration::from_secs_f64(12.5), Duration::from_secs(596), "https://img.test/bunny.jpg"));

    tv.set_cast_paused(true);
    let paused = cast_until(&handle, |m| m.as_ref().is_some_and(|m| m.paused)).await.unwrap();
    assert_eq!(paused.title, "Big Buck Bunny", "a status without metadata keeps the item");

    tv.cast(FakeCasting { title: "Sintel".into(), subtitle: "Blender".into(), ..film() });
    let next = cast_until(&handle, |m| m.as_ref().is_some_and(|m| m.title == "Sintel")).await.unwrap();
    assert_eq!(next.subtitle, "Blender");

    tv.stop_casting();
    cast_until(&handle, Option::is_none).await;
}

#[tokio::test]
async fn an_app_that_says_nothing_of_media_shows_nothing() {
    let tv = FakeTv::start().await;
    tv.open_silent_app("Netflix");
    let handle = cast::follow(tv.endpoint());
    handle.set_wanted(true);
    eventually("a sender connected", || tv.cast_senders() == 1).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(handle.media(), None);
    tv.cast(film());
    cast_until(&handle, Option::is_some).await;
    tv.open_silent_app("Netflix");
    cast_until(&handle, Option::is_none).await;
}

#[tokio::test]
async fn a_seek_goes_from_where_it_is_and_stays_within_the_item() {
    let tv = FakeTv::start().await;
    tv.cast(FakeCasting { paused: true, position_seconds: 100.0, ..film() });
    let handle = cast::follow(tv.endpoint());
    handle.seek_by(10);
    handle.set_wanted(true);
    cast_until(&handle, Option::is_some).await;
    handle.seek_by(-30);
    cast_until(&handle, |m| m.as_ref().is_some_and(|m| m.position == Duration::from_secs(70))).await;
    handle.seek_by(10_000);
    handle.seek_by(-10_000);
    eventually("the seeks", || tv.seeks().len() == 3).await;
    assert_eq!(tv.seeks(), [70.0, 596.0, 0.0], "the one sent before anything was known is dropped");
}

#[tokio::test]
async fn an_unwanted_receiver_is_left_alone_and_a_box_without_one_is_just_silent() {
    let tv = FakeTv::start().await;
    tv.cast(film());
    let handle = cast::follow(tv.endpoint());
    handle.set_wanted(true);
    cast_until(&handle, Option::is_some).await;
    handle.set_wanted(false);
    cast_until(&handle, Option::is_none).await;
    eventually("the sender gone", || tv.cast_senders() == 0).await;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let none = cast::follow(androidtv::Endpoint::new("127.0.0.1").with_cast_port(port));
    none.set_wanted(true);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(none.media(), None);
}
