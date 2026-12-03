//! Doing a command to the live window. Input goes in through `input::inject`, the same door as the remote's own keys
//! and touchscreen, so it behaves exactly alike. A command's timeline runs to its end before `execute` returns.

use super::{Command, Do};
use crate::app::flags::Flag;
use crate::hardware::audio;
use crate::app::session::data_dir;
use crate::app::UiAction;
use crate::input::inject::dispatch;
use crate::input::slider::Gesture;
use crate::view::screen::{page_name, Screen};
use crate::{AppWindow, Control, InputKind, Kb, KbPurpose, Nav, PageId, Sys, Voice, Wifi};
use image::ImageEncoder;
use serde::Serialize;
use slint::{ComponentHandle, Model as _, SharedString};
use std::path::Path;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

/// How long to wait for an asleep remote to wake before the input goes in anyway, and how often to look.
const WAKE_WAIT: Duration = Duration::from_secs(2);
const WAKE_LOOK: Duration = Duration::from_millis(100);

/// What a step may need besides the window.
pub(crate) struct Ctx<'a> {
    pub actions: &'a mpsc::UnboundedSender<UiAction>,
    /// Where `snap` saves its pictures: none when filming.
    pub out: Option<&'a Path>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Flow {
    Go,
    /// It was the last.
    Stop,
}

/// A key on the keyboard: in the grid, or in the quick strip above it.
enum OnKeyboard {
    Key(i32),
    Quick(i32),
}

/// Where a keyboard key with this label is, if it is on screen.
fn key_with(app: &AppWindow, label: &str) -> Option<OnKeyboard> {
    let matches = |l: &SharedString| l == label || (label.len() == 1 && l.eq_ignore_ascii_case(label));
    let kb = app.global::<Kb>();
    let grid = kb.get_keys().iter().position(|k| matches(&k.label)).map(|i| OnKeyboard::Key(i as i32));
    grid.or_else(|| kb.get_quick().iter().position(|k| matches(&k.label)).map(|i| OnKeyboard::Quick(i as i32)))
}

fn press_key(app: &AppWindow, key: OnKeyboard) {
    match key {
        OnKeyboard::Key(i) => app.global::<Kb>().invoke_tap(i),
        OnKeyboard::Quick(i) => app.global::<Kb>().invoke_tap_quick(i),
    }
}

/// The keyboard as a setup screen would open it for this kind, with made-up text around it.
pub(crate) fn open_keyboard(app: &AppWindow, kind: InputKind) {
    let kb = app.global::<Kb>();
    kb.set_kind(kind);
    let (title, caption, text) = match kind {
        InputKind::Password => {
            kb.set_purpose(KbPurpose::WifiPassword);
            app.global::<Wifi>().set_target(crate::WifiRow { ssid: "HomeNetwork".into(), secured: true, ..Default::default() });
            kb.invoke_reset();
            app.go_to(PageId::Keyboard, 0);
            return;
        }
        InputKind::Url => ("Home Assistant", "Address", ""),
        InputKind::Email => ("Sign in", "Email", ""),
        InputKind::Text => ("Rename input", "Name", "Living room TV"),
    };
    kb.set_purpose(KbPurpose::Text);
    kb.set_title(title.into());
    kb.set_caption(caption.into());
    kb.invoke_start(text.into());
    app.go_to(PageId::Keyboard, 0);
}

fn snap(app: &AppWindow, path: &Path) {
    let saved = app.window().take_snapshot().map_err(anyhow::Error::from).and_then(|buf| {
        image::save_buffer(path, buf.as_bytes(), buf.width(), buf.height(), image::ColorType::Rgba8)?;
        Ok(())
    });
    println!("{} {saved:?}", path.display());
}

/// Does one step on the UI thread.
pub(crate) fn perform(app: &AppWindow, act: &Do, ctx: &Ctx) -> Flow {
    match act {
        Do::Nop => {}
        Do::Input(event) => dispatch(app, event.clone()),
        Do::Slide(steps) => {
            let _ = ctx.actions.send(UiAction::Slider(Gesture::Steps(*steps)));
        }
        Do::TypeFile(path) => match std::fs::read_to_string(path) {
            Ok(text) => text.trim().chars().for_each(|c| {
                perform(app, &Do::KbTap(c.to_string()), ctx);
            }),
            Err(e) => tracing::warn!("command: {}: {e}", path.display()),
        },
        Do::KbTap(label) => {
            // Digits and symbols live on the other layout; capitals need shift, which a script doesn't ask for.
            let found = key_with(app, label).or_else(|| {
                press_key(app, key_with(app, "123").or_else(|| key_with(app, "abc"))?);
                key_with(app, label)
            });
            match found {
                Some(key) => press_key(app, key),
                None => tracing::warn!("command: no key {label:?} on the keyboard"),
            }
        }
        Do::Page(page) => app.go_to(*page, 0),
        Do::Keyboard(kind) => open_keyboard(app, *kind),
        Do::Onboarding => app.global::<crate::Onboard>().invoke_begin(),
        Do::Boot => crate::app::boot::play(app),
        Do::Snap(name) => {
            if let Some(dir) = ctx.out {
                snap(app, &dir.join(format!("{name}.png")));
            }
        }
        Do::Awake => {
            app.global::<Sys>().set_charge_card(false);
            app.global::<Sys>().set_resting(false);
        }
        Do::Charger(on) => crate::view::set_charging(app, *on),
        Do::Quit => return Flow::Stop,
    }
    Flow::Go
}

/// What a command gives back.
pub(crate) enum Outcome {
    Done,
    Data(serde_json::Value),
    Screenshot(Shot),
}

pub(crate) struct Shot {
    pub width: u32,
    pub height: u32,
    pub png: Vec<u8>,
    pub capture_ms: f32,
    pub encode_ms: f32,
}

/// What the remote shows, as far as a client needs to know where it is.
#[derive(Serialize)]
struct State {
    page: &'static str,
    focus: i32,
    input: String,
    voice: String,
    awake: bool,
    battery: i32,
    charging: bool,
}

fn state(app: &AppWindow) -> State {
    State {
        page: page_name(app.global::<Nav>().get_page()),
        focus: app.global::<Nav>().get_focus(),
        input: app.global::<Control>().get_input().to_string(),
        voice: format!("{:?}", app.global::<Voice>().get_stage()).to_lowercase(),
        awake: app.global::<Sys>().get_awake(),
        battery: app.global::<Sys>().get_battery(),
        charging: app.global::<Sys>().get_charging(),
    }
}

fn flags(change: Option<(Flag, bool)>) -> anyhow::Result<serde_json::Value> {
    let dir = data_dir();
    if let Some((flag, on)) = change {
        flag.set(&dir, on)?;
    }
    Ok(Flag::ALL.into_iter().map(|f| (f.name().to_owned(), serde_json::Value::Bool(f.get(&dir)))).collect::<serde_json::Map<_, _>>().into())
}

/// Runs on the UI thread and hands back what `f` returns.
async fn on_ui<T: Send + 'static>(weak: &slint::Weak<AppWindow>, f: impl FnOnce(AppWindow) -> T + Send + 'static) -> anyhow::Result<T> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    weak.upgrade_in_event_loop(move |app| drop(tx.send(f(app))))?;
    Ok(rx.await?)
}

/// Captured on the UI thread, which owns the window, and encoded here, off it.
async fn screenshot(weak: &slint::Weak<AppWindow>) -> anyhow::Result<Shot> {
    let (shot, capture) = on_ui(weak, |app| {
        let start = Instant::now();
        (app.window().take_snapshot(), start.elapsed())
    })
    .await?;
    let shot = shot?;
    let start = Instant::now();
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new_with_quality(&mut png, image::codecs::png::CompressionType::Fast, image::codecs::png::FilterType::Adaptive)
        .write_image(shot.as_bytes(), shot.width(), shot.height(), image::ExtendedColorType::Rgba8)?;
    Ok(Shot { width: shot.width(), height: shot.height(), png, capture_ms: capture.as_secs_f32() * 1000.0, encode_ms: start.elapsed().as_secs_f32() * 1000.0 })
}

/// A real key wakes the remote through the core; virtual input has to ask for it, then wait for the screen.
async fn wake(weak: &slint::Weak<AppWindow>, actions: &mpsc::UnboundedSender<UiAction>) {
    let awake = || on_ui(weak, |app| app.global::<Sys>().get_awake());
    if awake().await.unwrap_or(true) {
        return;
    }
    let _ = actions.send(UiAction::Wake);
    let until = Instant::now() + WAKE_WAIT;
    while Instant::now() < until && !awake().await.unwrap_or(true) {
        tokio::time::sleep(WAKE_LOOK).await;
    }
}

/// Runs a command for a client, its whole timeline, and hands back what it answers.
pub(crate) async fn execute(command: Command, weak: &slint::Weak<AppWindow>, actions: &mpsc::UnboundedSender<UiAction>) -> anyhow::Result<Outcome> {
    match command {
        Command::State => return Ok(Outcome::Data(serde_json::to_value(on_ui(weak, |app| state(&app)).await?)?)),
        Command::Screenshot => return Ok(Outcome::Screenshot(screenshot(weak).await?)),
        Command::Flag(change) => return Ok(Outcome::Data(flags(change)?)),
        Command::Pin(pin) => {
            let dir = crate::app::session::data_dir();
            if let Some(pin) = &pin {
                crate::app::software::keep_pin(&dir, pin).map_err(anyhow::Error::msg)?;
            }
            return Ok(Outcome::Data(serde_json::json!({ "pin": crate::app::software::kept_pin(&dir) })));
        }
        Command::Audio => return Ok(Outcome::Data(tokio::task::spawn_blocking(audio::report).await?)),
        Command::Sound(sound, volume, lead) => {
            let played = tokio::task::spawn_blocking(move || audio::try_play(audio::Source::Sound(sound), volume, lead)).await?;
            return Ok(Outcome::Data(played.map_err(anyhow::Error::msg)?));
        }
        Command::Sweep(volume, length) => {
            let played = tokio::task::spawn_blocking(move || audio::try_play(audio::Source::Sweep(length), volume, audio::SWEEP_LEAD)).await?;
            return Ok(Outcome::Data(played.map_err(anyhow::Error::msg)?));
        }
        _ => {}
    }
    let steps = command.timeline();
    if steps.iter().any(|(_, act)| act.wakes()) {
        wake(weak, actions).await;
    }
    for (after, act) in steps {
        tokio::time::sleep(after).await;
        if act == Do::Nop {
            continue;
        }
        let actions = actions.clone();
        on_ui(weak, move |app| perform(&app, &act, &Ctx { actions: &actions, out: None })).await?;
    }
    Ok(Outcome::Done)
}
