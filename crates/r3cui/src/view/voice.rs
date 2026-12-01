//! The voice session on screen: its words, and the aurora that rises while it listens.

use crate::i18n;
use crate::app::meter;
use crate::view::aurora::{self, Look};
use crate::view::ease::Bezier;
use crate::{AppWindow, Motion, Onboard, OnboardStep, Sample, Sys, Theme, Voice as Shown, VoiceStage};
use r3cui_sdk::api::{Voice, VoiceFailure, VoicePhase};
use slint::ComponentHandle;
use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

const FRAME: Duration = Duration::from_millis(33);
/// The warm-up: from the press the light spreads out from the bottom centre, then climbs the sides, while the screen
/// behind recedes: a quick hop as the key goes down, a coast, then a rush, arriving as the microphone comes on
/// (`HOLD`); tuned live on the web configurator's /tune page. Until then
/// it is muted; once the first audio is in, it blooms into its colours.
const WARM: Duration = crate::app::voice::HOLD;
const WARM_CURVE: [f32; 4] = [0.09, 0.12, 0.93, -0.03];
/// The light is one front on one curve: along the bottom from the centre, then up the sides. Each leg gets the share
/// of the warm-up its distance on screen takes (about 240 px across, 320 px up), so the front keeps its pace round the
/// corner; the climb starts as it rounds it. Eased separately, the legs would stop at the corner.
const SPREAD_UNTIL: f32 = 0.45;
const CLIMB_FROM: f32 = 0.38;

/// The warm-up's shape: the constants above, or what the web configurator's tuning page set until r3cui restarts.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct WarmTuning {
    pub(crate) curve: [f32; 4],
    pub(crate) spread_until: f32,
    pub(crate) climb_from: f32,
}

const DEFAULT_TUNING: WarmTuning = WarmTuning { curve: WARM_CURVE, spread_until: SPREAD_UNTIL, climb_from: CLIMB_FROM };
static TUNING: std::sync::RwLock<WarmTuning> = std::sync::RwLock::new(DEFAULT_TUNING);

pub(crate) fn tuning() -> WarmTuning {
    *TUNING.read().unwrap()
}

/// A curve's x handles stay within the warm-up; the climb starts before the spread ends, both inside it.
pub(crate) fn tune(t: WarmTuning) -> Result<WarmTuning, String> {
    let [x1, y1, x2, y2] = t.curve;
    if !t.curve.iter().all(|v| v.is_finite()) || !(0.0..=1.0).contains(&x1) || !(0.0..=1.0).contains(&x2) || y1.abs() > 2.0 || y2.abs() > 2.0 {
        return Err("The curve's x handles go from 0 to 1".into());
    }
    if !(0.05..=1.0).contains(&t.spread_until) || !(0.0..0.95).contains(&t.climb_from) {
        return Err("The spread ends and the climb starts within the warm-up".into());
    }
    *TUNING.write().unwrap() = t;
    Ok(t)
}
/// A glint even before the light has spread.
const SPREAD_FIRST: f32 = 0.02;
const BLOOM: Duration = Duration::from_millis(250);
/// How much colour and light the aurora keeps before the microphone is live.
const MUTED_COLOUR: f32 = 0.15;
const MUTED_DIM: f32 = 0.6;
/// The colours run along the edge, in turns a second: fast as it opens, slowing to rest, quicker with the voice.
const WHEEL_START: f32 = 2.35;
const WHEEL_REST: f32 = 0.03;
const WHEEL_EASE: Duration = Duration::from_millis(500);
const WHEEL_CURVE: Bezier = Bezier([0.215, 0.61, 0.355, 1.0]);
const WHEEL_TALK: f32 = 0.65;
/// How quickly it follows the voice getting louder, and quieter.
const ATTACK: Duration = Duration::from_millis(50);
const RELEASE: Duration = Duration::from_millis(280);
/// How quickly it settles once the voice has ended.
const SETTLE: Duration = Duration::from_millis(600);
/// Near enough to forward to stop.
const DEPTH_GONE: f32 = 0.002;
/// Set (in `settings.json`'s `env`, say) to time the aurora once at startup, for a device without a voice to hand.
const BENCH_ENV: &str = "R3CUI_AURORA_BENCH";
const BENCH_FRAMES: u32 = 90;
/// While it runs, how often the frame times are logged.
const REPORT_EVERY: u32 = 150;

pub(crate) fn show(app: &AppWindow, voice: Option<&Voice>) {
    let v = app.global::<Shown>();
    let Some(voice) = voice else {
        let stage = v.get_stage();
        if stage != VoiceStage::Off {
            v.set_cut_short(matches!(stage, VoiceStage::Listening | VoiceStage::Thinking));
            v.set_stage(VoiceStage::Off);
        }
        return;
    };
    let (stage, answer) = match voice.phase {
        VoicePhase::Listening => (VoiceStage::Listening, String::new()),
        VoicePhase::Thinking => (VoiceStage::Thinking, String::new()),
        VoicePhase::Answered { .. } => (VoiceStage::Answered, voice.answer.clone()),
        VoicePhase::Failed(f) => (VoiceStage::Failed, failure(f).to_string()),
    };
    v.set_stage(stage);
    v.set_session(voice.session as i32);
    v.set_heard(voice.heard.as_str().into());
    v.set_answer(answer.into());
}

fn failure(f: VoiceFailure) -> &'static str {
    match f {
        VoiceFailure::NoTextRecognized => i18n::tr("Didn't catch that"),
        VoiceFailure::Timeout => i18n::tr("No answer in time"),
        VoiceFailure::ServiceUnavailable => i18n::tr("Voice isn't reachable"),
        VoiceFailure::InvalidAudio => i18n::tr("The audio didn't come through"),
        VoiceFailure::Unexpected => i18n::tr("Something went wrong"),
    }
}

/// The seed of the aurora on screen; a frame drawn for any other is from a session already gone, and dropped.
static SHOWING: AtomicU32 = AtomicU32::new(0);
/// The session whose microphone is live.
static LIVE: AtomicU32 = AtomicU32::new(0);

/// The first of `session`'s audio is in: the aurora blooms.
pub(crate) fn live(session: u32) {
    LIVE.store(session, Ordering::SeqCst);
}

/// One session's aurora as it moves.
struct Scene {
    session: i32,
    look: Look,
    began: Instant,
    last: Instant,
    /// 0 muted to 1 in full colour.
    bloom: f32,
    /// How far the screen behind has receded, 0 to 1; it eases back once the overlay closes.
    depth: f32,
}

/// Where a drawn frame goes, on the UI thread, with the seed it was drawn for.
type Deliver = fn(&AppWindow, slint::SharedPixelBuffer<slint::Rgba8Pixel>, u32);

/// Draws aurora frames off the UI thread, always the newest asked for, and hands each to the window.
fn painter(weak: slint::Weak<AppWindow>, deliver: Deliver) -> std::sync::mpsc::Sender<(Look, [[f32; 3]; 4])> {
    let (tx, rx) = std::sync::mpsc::channel::<(Look, [[f32; 3]; 4])>();
    std::thread::spawn(move || {
        let (mut frames, mut total, mut longest) = (0u32, Duration::ZERO, Duration::ZERO);
        while let Ok(mut job) = rx.recv() {
            // A slow frame is not worth drawing once a newer one is waiting.
            while let Ok(newer) = rx.try_recv() {
                job = newer;
            }
            let start = Instant::now();
            let pixels = aurora::render(&job.0, &job.1);
            let took = start.elapsed();
            (frames, total, longest) = (frames + 1, total + took, longest.max(took));
            if frames == REPORT_EVERY {
                tracing::info!("aurora: {frames} frames, mean {:.2} ms, longest {:.2} ms", total.as_secs_f64() * 1000.0 / f64::from(frames), longest.as_secs_f64() * 1000.0);
                (frames, total, longest) = (0, Duration::ZERO, Duration::ZERO);
            }
            let seed = job.0.seed;
            let _ = weak.upgrade_in_event_loop(move |app| deliver(&app, pixels, seed));
        }
    });
    tx
}

/// Times the aurora off the UI thread, at full voice, when `R3CUI_AURORA_BENCH` is set.
pub(crate) fn bench_aurora() {
    if std::env::var_os(BENCH_ENV).is_none() {
        return;
    }
    std::thread::spawn(|| {
        let palette = aurora::palette((0x2E, 0x7B, 0xFF));
        let (mut total, mut longest) = (Duration::ZERO, Duration::ZERO);
        for i in 0..BENCH_FRAMES {
            let x = i as f32 / BENCH_FRAMES as f32;
            let look = Look { seed: 7, flow: x * 4.0, spread: 1.0, reach: 1.0, level: 0.5 + 0.5 * (x * 20.0).sin(), bands: [0.5; 4], dim: 0.0, spike: 0.0, wheel: x };
            let start = Instant::now();
            std::hint::black_box(aurora::render(&look, &palette));
            let took = start.elapsed();
            total += took;
            longest = longest.max(took);
        }
        tracing::info!("aurora bench: {}x{}, {BENCH_FRAMES} frames, mean {:.2} ms, longest {:.2} ms", aurora::W, aurora::H, total.as_secs_f64() * 1000.0 / f64::from(BENCH_FRAMES), longest.as_secs_f64() * 1000.0);
    });
}

/// Moves `cur` toward `target`, at `attack` rising and `release` falling.
/// Each colour drawn toward its own grey, keeping `colour` of it.
fn muted(palette: [[f32; 3]; 4], colour: f32) -> [[f32; 3]; 4] {
    palette.map(|[r, g, b]| {
        let grey = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        [r, g, b].map(|c| grey + (c - grey) * colour)
    })
}

fn follow(cur: f32, target: f32, dt: f32, attack: Duration, release: Duration) -> f32 {
    let tau = if target > cur { attack } else { release }.as_secs_f32();
    cur + (target - cur) * (1.0 - (-dt / tau).exp())
}

/// One frame of the aurora's motion, `since` it began and `dt` after the last: it follows the voice, settles once the
/// answer is being worked out, and the front spreads and climbs as the warm-up (`warm`, 0 to 1) goes.
fn advance(l: &mut Look, heard: &meter::Heard, listening: bool, bloom: f32, warm: f32, since: Duration, dt: f32) {
    let tn = tuning();
    let part = |of: Duration| since.as_secs_f32() / of.as_secs_f32();
    l.level = follow(l.level, heard.level, dt, ATTACK, RELEASE);
    for (b, target) in l.bands.iter_mut().zip(heard.bands) {
        *b = follow(*b, target, dt, ATTACK, RELEASE);
    }
    let settled = follow(l.dim, if listening { 0.0 } else { 1.0 }, dt, SETTLE, SETTLE);
    l.dim = settled.max(MUTED_DIM * (1.0 - bloom));
    l.spread = (warm / tn.spread_until).clamp(SPREAD_FIRST, 1.0);
    l.reach = ((warm - tn.climb_from) / (1.0 - tn.climb_from)).clamp(0.0, 1.0);
    l.spike = 0.0;
    l.wheel += dt * (WHEEL_START + (WHEEL_REST - WHEEL_START) * WHEEL_CURVE.at(part(WHEEL_EASE)) + WHEEL_TALK * l.level);
    l.flow += dt * (1.0 + 3.0 * l.level) * (1.0 - 0.6 * l.dim);
}

fn palette_for(accent: (u8, u8, u8), bloom: f32) -> [[f32; 3]; 4] {
    muted(aurora::palette(accent), MUTED_COLOUR + (1.0 - MUTED_COLOUR) * bloom)
}

/// Redraws the aurora while the voice overlay is up; each session gets its own seed.
pub(crate) fn animate_aurora(app: &AppWindow) -> slint::Timer {
    let weak = app.as_weak();
    let paint = painter(app.as_weak(), |app, pixels, seed| {
        if SHOWING.load(Ordering::SeqCst) == seed {
            app.global::<Shown>().set_aurora(slint::Image::from_rgba8(pixels));
        }
    });
    let scene: RefCell<Option<Scene>> = RefCell::new(None);
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, FRAME, move || {
        let Some(app) = weak.upgrade() else { return };
        let stage = app.global::<Shown>().get_stage();
        let mut scene = scene.borrow_mut();
        let now = Instant::now();
        if stage == VoiceStage::Off {
            // The last frame stays to fade out with the overlay; nothing newer is drawn over it. The screen behind
            // comes forward again as it does under every overlay.
            SHOWING.store(0, Ordering::SeqCst);
            let Some(s) = scene.as_mut() else { return };
            let dt = now.duration_since(s.last).as_secs_f32();
            s.last = now;
            let recede = Duration::from_millis(app.global::<Motion>().get_recede() as u64);
            s.depth = follow(s.depth, 0.0, dt, recede, recede);
            app.global::<Shown>().set_depth(s.depth);
            if s.depth < DEPTH_GONE {
                app.global::<Shown>().set_depth(0.0);
                *scene = None;
            }
            return;
        }
        let session = app.global::<Shown>().get_session();
        // A new session, even one started straight from the last one's answer, starts from nothing.
        if scene.as_ref().is_none_or(|s| s.session != session) {
            let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.subsec_nanos()).max(1);
            SHOWING.store(seed, Ordering::SeqCst);
            app.global::<Shown>().set_aurora(slint::Image::default());
            let depth = scene.as_ref().map_or(0.0, |s| s.depth);
            *scene = Some(Scene { session, look: Look { seed, flow: 0.0, spread: 0.0, reach: 0.0, level: 0.0, bands: [0.0; 4], dim: 0.0, spike: 0.0, wheel: 0.0 }, began: now, last: now, bloom: 0.0, depth });
        }
        let Some(s) = scene.as_mut() else { return };
        let dt = now.duration_since(s.last).as_secs_f32();
        s.last = now;
        let listening = stage == VoiceStage::Listening;
        let live = LIVE.load(Ordering::SeqCst) == session as u32;
        let heard = if listening && live { meter::latest() } else { meter::Heard::default() };
        s.bloom = follow(s.bloom, if live { 1.0 } else { 0.0 }, dt, BLOOM, BLOOM);
        let since = now.duration_since(s.began);
        let part = |of: Duration| since.as_secs_f32() / of.as_secs_f32();
        let tn = tuning();
        let warm = Bezier(tn.curve).at(part(WARM));
        s.depth = warm;
        app.global::<Shown>().set_depth(s.depth);
        advance(&mut s.look, &heard, listening, s.bloom, warm, since, dt);
        let a = app.global::<Theme>().get_accent();
        let palette = palette_for((a.red(), a.green(), a.blue()), s.bloom);
        let _ = paint.send((s.look, palette));
    });
    timer
}

/// Whether the tour's sample aurora is on screen: on its first page or in its voice scene, and only while the screen is
/// lit, since a tour left on its first page would otherwise draw it all night.
fn sample_wanted(active: bool, welcome: bool, voice: VoiceStage, lit: bool) -> bool {
    active && lit && (welcome || voice != VoiceStage::Off)
}

/// The first-run tour's aurora, drawn only while the tour shows one (its first page, and its voice scene) from a made-up
/// voice; no session or microphone is involved, and nothing is drawn otherwise.
pub(crate) fn animate_sample_aurora(app: &AppWindow) -> slint::Timer {
    const SEED: u32 = 7;
    let weak = app.as_weak();
    let paint = painter(app.as_weak(), |app, pixels, _| app.global::<Sample>().set_aurora(slint::Image::from_rgba8(pixels)));
    let scene: RefCell<Option<(Look, Instant, Instant)>> = RefCell::new(None);
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, FRAME, move || {
        let Some(app) = weak.upgrade() else { return };
        let tour = app.global::<Onboard>();
        let welcome = tour.get_step() == OnboardStep::Welcome;
        let mut scene = scene.borrow_mut();
        if !sample_wanted(tour.get_active(), welcome, tour.get_voice(), app.global::<Sys>().get_lit()) {
            if scene.take().is_some() {
                app.global::<Sample>().set_aurora(slint::Image::default());
            }
            return;
        }
        let now = Instant::now();
        let (look, began, last) = scene.get_or_insert_with(|| (Look { seed: SEED, flow: 0.0, spread: 0.0, reach: 0.0, level: 0.0, bands: [0.0; 4], dim: 0.0, spike: 0.0, wheel: 0.0 }, now, now));
        let dt = now.duration_since(*last).as_secs_f32();
        *last = now;
        let since = now.duration_since(*began);
        let warm = Bezier(tuning().curve).at(since.as_secs_f32() / WARM.as_secs_f32());
        let listening = welcome || tour.get_voice() == VoiceStage::Listening;
        let heard = if listening { meter::made_up(since.as_secs_f32()) } else { meter::Heard::default() };
        advance(look, &heard, listening, 1.0, warm, since, dt);
        let a = app.global::<Theme>().get_accent();
        let _ = paint.send((*look, palette_for((a.red(), a.green(), a.blue()), 1.0)));
    });
    timer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tour_sample_draws_only_while_shown_on_a_lit_screen() {
        assert!(sample_wanted(true, true, VoiceStage::Off, true));
        assert!(sample_wanted(true, false, VoiceStage::Listening, true));
        assert!(!sample_wanted(true, true, VoiceStage::Off, false));
        assert!(!sample_wanted(true, false, VoiceStage::Off, true));
        assert!(!sample_wanted(false, true, VoiceStage::Off, true));
    }
}
