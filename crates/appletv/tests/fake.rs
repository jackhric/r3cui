use appletv::testing::{FakeAppleTv, FakeOptions};
use appletv::{connect, pair, AppleTvHandle, Attention, Credentials, Error, HidCommand, Link, MediaCommand, TvState};
use std::time::Duration;

const CLIENT_NAME: &str = "test remote";
const WAIT: Duration = Duration::from_secs(10);

async fn shown_code(tv: &FakeAppleTv) -> String {
    let mut code = tv.code();
    let shown = tokio::time::timeout(WAIT, code.wait_for(Option::is_some)).await.unwrap().unwrap().clone();
    shown.unwrap()
}

async fn paired(tv: &FakeAppleTv) -> Credentials {
    let mut pairing = pair(tv.endpoint(), CLIENT_NAME).await.unwrap();
    pairing.finish(&shown_code(tv).await).await.unwrap()
}

async fn until(handle: &AppleTvHandle, wanted: impl Fn(&TvState) -> bool) -> TvState {
    let mut state = handle.watch();
    let reached = *tokio::time::timeout(WAIT, state.wait_for(|s| wanted(s))).await.expect("the state never got there").unwrap();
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

async fn ready(tv: &FakeAppleTv) -> AppleTvHandle {
    let handle = connect(tv.endpoint(), &paired(tv).await);
    until(&handle, |s| s.link == Link::Up).await;
    handle
}

fn wrong(code: &str) -> String {
    format!("{:04}", (code.parse::<u16>().unwrap() + 1) % 10_000)
}

#[tokio::test]
async fn pairing_with_the_code_registers_the_remote_under_its_name() {
    let tv = FakeAppleTv::start().await;
    assert_eq!(tv.paired_clients(), 0);
    let credentials = paired(&tv).await;
    assert_eq!(tv.paired_clients(), 1);
    assert_eq!(tv.paired_names(), [CLIENT_NAME]);
    assert_eq!(credentials.tv_id, appletv::testing::FAKE_TV_ID.as_bytes());
    assert_eq!(credentials.to_string().parse::<Credentials>().unwrap(), credentials);
    assert_eq!(*tv.code().borrow(), None, "the code leaves the screen");
}

#[tokio::test]
async fn a_wrong_code_is_refused_and_the_next_one_shown_can_be_typed() {
    let tv = FakeAppleTv::start().await;
    let mut pairing = pair(tv.endpoint(), CLIENT_NAME).await.unwrap();
    let first = shown_code(&tv).await;
    assert!(matches!(pairing.finish("12ab").await, Err(Error::InvalidCode)));
    assert!(matches!(pairing.finish("123").await, Err(Error::InvalidCode)));
    assert!(matches!(pairing.finish(&wrong(&first)).await, Err(Error::WrongCode)));
    assert_eq!(tv.paired_clients(), 0);
    pairing.finish(&shown_code(&tv).await).await.unwrap();
    assert_eq!(tv.paired_clients(), 1);
}

#[tokio::test]
async fn buttons_media_and_launches_reach_the_tv() {
    let tv = FakeAppleTv::start().await;
    let handle = ready(&tv).await;
    handle.press(HidCommand::Select).unwrap();
    handle.press(HidCommand::Menu).unwrap();
    handle.media(MediaCommand::NextTrack).unwrap();
    handle.launch("com.fake.player").unwrap();
    handle.launch("https://tv.apple.com/show/1").unwrap();
    eventually("the commands", || tv.presses().len() == 2 && tv.media().len() == 1 && tv.launches().len() == 2).await;
    assert_eq!(tv.presses(), [HidCommand::Select, HidCommand::Menu]);
    assert_eq!(tv.media(), [MediaCommand::NextTrack]);
    assert_eq!(tv.launches(), ["com.fake.player", "https://tv.apple.com/show/1"]);
}

#[tokio::test]
async fn the_power_state_arrives_and_follows_the_tv() {
    let tv = FakeAppleTv::start().await;
    tv.set_attention(Attention::Screensaver);
    let handle = ready(&tv).await;
    let state = until(&handle, |s| s.attention.is_some()).await;
    assert_eq!((state.attention, state.on()), (Some(Attention::Screensaver), Some(true)));

    tv.set_attention(Attention::Asleep);
    assert_eq!(until(&handle, |s| s.attention == Some(Attention::Asleep)).await.on(), Some(false));
    handle.press(HidCommand::Wake).unwrap();
    until(&handle, |s| s.attention == Some(Attention::Awake)).await;
    handle.press(HidCommand::Sleep).unwrap();
    until(&handle, |s| s.attention == Some(Attention::Asleep)).await;
    assert_eq!(tv.presses(), [HidCommand::Wake, HidCommand::Sleep]);
}

#[tokio::test]
async fn a_tv_from_before_the_remote_session_still_takes_buttons() {
    let tv = FakeAppleTv::start_with(FakeOptions { remote_session: false, ..FakeOptions::default() }).await;
    let handle = ready(&tv).await;
    handle.press(HidCommand::Up).unwrap();
    eventually("the press", || tv.presses() == [HidCommand::Up]).await;
    until(&handle, |s| s.attention == Some(Attention::Awake)).await;
}

#[tokio::test]
async fn it_reconnects_after_the_tv_drops_it() {
    let tv = FakeAppleTv::start().await;
    let handle = ready(&tv).await;
    assert_eq!(tv.accepted(), 1);
    tv.kick();
    until(&handle, |s| s.link == Link::Down).await;
    assert!(matches!(handle.press(HidCommand::Home), Err(Error::NotConnected)));
    until(&handle, |s| s.link == Link::Up).await;
    assert_eq!(tv.accepted(), 2);
    handle.press(HidCommand::Home).unwrap();
    eventually("the press after reconnecting", || tv.presses() == [HidCommand::Home]).await;
}

#[tokio::test]
async fn a_tv_that_forgot_us_reports_that_pairing_is_needed() {
    let tv = FakeAppleTv::start().await;
    let handle = ready(&tv).await;
    tv.forget_clients();
    until(&handle, |s| s.link == Link::NotPaired).await;
}

#[tokio::test]
async fn another_tv_at_the_same_address_is_not_the_one_paired_with() {
    let (ours, other) = (FakeAppleTv::start().await, FakeAppleTv::start().await);
    let credentials = paired(&ours).await;
    paired(&other).await;
    let handle = connect(other.endpoint(), &credentials);
    until(&handle, |s| s.link == Link::NotPaired).await;
    assert_eq!(other.accepted(), 0);
}

#[tokio::test]
async fn an_unreachable_tv_is_not_connected() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let tv = FakeAppleTv::start().await;
    let handle = connect(appletv::Endpoint::new("127.0.0.1").with_port(port), &paired(&tv).await);
    until(&handle, |s| s.link == Link::Down).await;
    assert!(matches!(handle.press(HidCommand::Home), Err(Error::NotConnected)));
}
