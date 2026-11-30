//! Cue sounds. As the stock UI does, r3cui plays its own: on the remote straight to the sound card (`alsa`), from a
//! thread of its own; on the desktop by piping the WAV to `aplay`, unless `R3CUI_ALSA` asks for the remote's way.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    Confirm,
    Success,
    Error,
}

impl Sound {
    pub(crate) const ALL: [Sound; 3] = [Sound::Confirm, Sound::Success, Sound::Error];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Confirm => "confirm",
            Self::Success => "success",
            Self::Error => "error",
        }
    }

    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }

    fn wav(self, set: Set) -> &'static [u8] {
        macro_rules! wav {
            ($set:literal) => {
                match self {
                    Self::Confirm => include_bytes!(concat!("../../assets/sounds/", $set, "/confirm.wav")).as_slice(),
                    Self::Success => include_bytes!(concat!("../../assets/sounds/", $set, "/success.wav")).as_slice(),
                    Self::Error => include_bytes!(concat!("../../assets/sounds/", $set, "/error.wav")).as_slice(),
                }
            };
        }
        match set {
            Set::Classic => wav!("classic"),
            Set::Glass => wav!("glass"),
            Set::Blip => wav!("blip"),
            Set::Tick => wav!("tick"),
        }
    }
}

/// A family of the cue sounds, made by `scripts/gen-sounds.py`: the same three cues, in another voice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Set {
    /// Plain tones.
    #[default]
    Classic,
    /// Small bells.
    Glass,
    /// Chirps.
    Blip,
    /// Ticks.
    Tick,
}

impl Set {
    pub(crate) const ALL: [Set; 4] = [Set::Classic, Set::Glass, Set::Blip, Set::Tick];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::Glass => "Glass",
            Self::Blip => "Blip",
            Self::Tick => "Tick",
        }
    }
}

/// The set the sounds are played from, as its place in `Set::ALL`: the lab changes it, to hear the others in use.
static SET: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub(crate) fn set() -> Set {
    Set::ALL[SET.load(std::sync::atomic::Ordering::Relaxed) % Set::ALL.len()]
}

pub(crate) fn use_set(set: Set) {
    SET.store(Set::ALL.iter().position(|s| *s == set).unwrap_or(0), std::sync::atomic::Ordering::Relaxed);
}

use crate::hardware::alsa;
use std::time::Duration;

pub trait Backend: Send {
    /// Returns at once; `volume` is 0 to 1.
    fn play(&mut self, sound: Sound, volume: f32);
}

/// The WAV with every 16-bit sample scaled by `volume`.
#[cfg(not(feature = "device"))]
pub fn scaled(wav: &[u8], volume: f32) -> Vec<u8> {
    let mut out = wav.to_vec();
    let Some(at) = wav.windows(4).position(|w| w == b"data") else { return out };
    let start = at + 8;
    for pair in out.get_mut(start..).unwrap_or_default().as_chunks_mut::<2>().0 {
        let v = i16::from_le_bytes(*pair);
        pair.copy_from_slice(&((f32::from(v) * volume.clamp(0.0, 1.0)) as i16).to_le_bytes());
    }
    out
}

#[cfg(not(feature = "device"))]
struct Aplay {
    missing: bool,
}

#[cfg(not(feature = "device"))]
impl Backend for Aplay {
    fn play(&mut self, sound: Sound, volume: f32) {
        use std::io::Write;
        use std::process::{Command, Stdio};
        if self.missing || volume <= 0.0 {
            return;
        }
        let child = Command::new("aplay").args(["-q", "-t", "wav", "-"]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
        let mut child = match child {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!("no aplay, cue sounds are off: {e}");
                self.missing = true;
                return;
            }
        };
        let wav = scaled(sound.wav(set()), volume);
        std::thread::spawn(move || {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(&wav);
            }
            let _ = child.wait();
        });
    }
}

/// A sound as samples: one channel, 16-bit.
#[derive(Debug, PartialEq)]
struct Clip {
    rate: u32,
    samples: Vec<i16>,
}

/// Reads a 16-bit WAV, keeping its first channel.
fn clip(wav: &[u8]) -> Option<Clip> {
    let chunk = |id: &[u8; 4]| {
        let at = wav.windows(4).position(|w| w == id)?;
        let len = u32::from_le_bytes(wav.get(at + 4..at + 8)?.try_into().ok()?) as usize;
        wav.get(at + 8..(at + 8 + len).min(wav.len()))
    };
    let fmt = chunk(b"fmt ")?;
    let channels = usize::from(u16::from_le_bytes(fmt.get(2..4)?.try_into().ok()?)).max(1);
    let rate = u32::from_le_bytes(fmt.get(4..8)?.try_into().ok()?);
    let samples = chunk(b"data")?.as_chunks::<2>().0.iter().step_by(channels).map(|p| i16::from_le_bytes(*p)).collect();
    Some(Clip { rate, samples })
}

/// How long the card is fed silence after a clip, so its end is not cut.
const TAIL: Duration = Duration::from_millis(30);

/// A clip as the frames a card set up as `setup` takes: at its rate (a straight line between samples), in each of
/// its channels, at `volume`, after `lead` of silence and with a short silence after.
fn frames(clip: &Clip, volume: f32, setup: alsa::Setup, lead: Duration) -> Vec<u8> {
    let volume = volume.clamp(0.0, 1.0);
    let step = f64::from(clip.rate) / f64::from(setup.rate.max(1));
    let count = (clip.samples.len() as f64 / step) as usize;
    let tail = (TAIL.as_secs_f64() * f64::from(setup.rate)) as usize;
    let lead = (lead.as_secs_f64() * f64::from(setup.rate)) as usize;
    let at = |i: usize| f32::from(clip.samples.get(i).copied().unwrap_or(0));
    let sample = |n: usize| {
        let place = n as f64 * step;
        let (i, t) = (place as usize, place.fract() as f32);
        ((at(i) * (1.0 - t) + at(i + 1) * t) * volume) as i16
    };
    let mut out = Vec::new();
    for n in 0..lead + count + tail {
        let s = if (lead..lead + count).contains(&n) { sample(n - lead) } else { 0 };
        for _ in 0..setup.channels {
            match setup.format {
                alsa::Format::S16 => out.extend_from_slice(&s.to_le_bytes()),
                alsa::Format::S32 => out.extend_from_slice(&(i32::from(s) << 16).to_le_bytes()),
            }
        }
    }
    out
}

/// The rate the sounds are made at and the remote's card is asked for. At 48 kHz the remote played everything
/// warped; at this it is clean.
const RATE: u32 = 16_000;

/// The rates to ask a card for, best first: ours, then the two every card has one of.
fn rates() -> [u32; 3] {
    [RATE, 48_000, 44_100]
}

/// The first playback node that opens and takes a setup.
fn open_card() -> Result<(String, alsa::Pcm), String> {
    let nodes = alsa::nodes().map_err(|e| format!("no /dev/snd: {e}"))?;
    let mut why = "no playback node in /dev/snd".to_string();
    for node in nodes {
        match alsa::Pcm::open(&node, &rates()) {
            Ok(pcm) => return Ok((node, pcm)),
            Err(e) => why = format!("{node}: {e}"),
        }
    }
    Err(why)
}

/// How long the card stays open after a sound, ready for the next; then it is let go for whatever else wants it.
const LINGER: Duration = Duration::from_secs(3);

/// What to play: one of the cue sounds, or the climbing tone.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Source {
    Sound(Sound),
    Sweep(Duration),
}

/// One thing for the card to play, in place of whatever it is playing.
struct Job {
    source: Source,
    volume: f32,
    /// Silence first.
    lead: Duration,
    /// Where to say how it went, for a caller that waits to hear.
    reply: Option<std::sync::mpsc::Sender<Result<serde_json::Value, String>>>,
}

/// The one thread that has the sound card: everything r3cui plays goes through it, so nothing of ours finds the
/// card busy with something else of ours.
fn player() -> &'static std::sync::mpsc::Sender<Job> {
    static PLAYER: std::sync::OnceLock<std::sync::mpsc::Sender<Job>> = std::sync::OnceLock::new();
    PLAYER.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<Job>();
        std::thread::spawn(move || {
            let mut card: Option<(String, alsa::Pcm)> = None;
            let mut warned = false;
            loop {
                let next = if card.is_some() { rx.recv_timeout(LINGER) } else { rx.recv().map_err(|_| std::sync::mpsc::RecvTimeoutError::Disconnected) };
                let job = match next {
                    Ok(job) => job,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                        card = None;
                        continue;
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                };
                let played = play(&mut card, &job);
                if let Err(e) = &played {
                    // A cue has nobody to tell: say so once, not at every key.
                    if job.reply.is_some() || !warned {
                        tracing::warn!(source = ?job.source, "audio: {e}");
                    }
                    warned = true;
                    card = None;
                }
                if let Some(reply) = job.reply {
                    let _ = reply.send(played);
                }
            }
        });
        tx
    })
}

/// Opens the card if it is not, and starts `job` playing; what it played in, for whoever asked.
fn play(card: &mut Option<(String, alsa::Pcm)>, job: &Job) -> Result<serde_json::Value, String> {
    if card.is_none() {
        let opened = open_card()?;
        tracing::debug!(node = opened.0, setup = ?opened.1.setup, "audio: card open");
        *card = Some(opened);
    }
    let Some((node, pcm)) = card.as_mut() else { return Err("no sound card".into()) };
    let clip = match job.source {
        Source::Sound(sound) => clip(sound.wav(set())).ok_or("the sound is not a WAV")?,
        Source::Sweep(length) => sweep(length),
    };
    let bytes = frames(&clip, job.volume, pcm.setup, job.lead);
    let started = std::time::Instant::now();
    pcm.play(&bytes).map_err(|e| format!("{node}: {e}"))?;
    let frame = pcm.setup.channels as usize * if pcm.setup.format == alsa::Format::S16 { 2 } else { 4 };
    let length = Duration::from_secs_f64((bytes.len() / frame.max(1)) as f64 / f64::from(pcm.setup.rate.max(1)));
    Ok(serde_json::json!({
        "node": node, "format": format!("{:?}", pcm.setup.format), "channels": pcm.setup.channels, "rate": pcm.setup.rate, "buffer": pcm.setup.buffer,
        "bytes": bytes.len(), "write_ms": started.elapsed().as_secs_f64() * 1000.0, "length_ms": length.as_millis() as u64,
    }))
}

/// The silence a cue sound leads with unless the lab says otherwise: the card rasps for its first instant after
/// standing idle, and this lets that pass unheard.
pub(crate) const CUE_LEAD_MS: u32 = 125;

static CUE_LEAD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(CUE_LEAD_MS);

pub(crate) fn set_cue_lead(lead: Duration) {
    CUE_LEAD.store(lead.as_millis() as u32, std::sync::atomic::Ordering::Relaxed);
}

/// Plays `source` now, after `lead` of silence, whatever the sound setting says, and does not wait for it.
pub(crate) fn start(source: Source, volume: f32, lead: Duration) {
    let _ = player().send(Job { source, volume, lead, reply: None });
}

/// The same, waiting to hear how it went: for the `sound` and `sweep` commands.
pub(crate) fn try_play(source: Source, volume: f32, lead: Duration) -> Result<serde_json::Value, String> {
    let (reply, heard) = std::sync::mpsc::channel();
    player().send(Job { source, volume, lead, reply: Some(reply) }).map_err(|_| "the sound thread has gone")?;
    heard.recv().map_err(|_| "the sound thread has gone")?
}

/// The cue sounds through the sound card.
struct Card;

impl Backend for Card {
    fn play(&mut self, sound: Sound, volume: f32) {
        if volume > 0.0 {
            start(Source::Sound(sound), volume, Duration::from_millis(u64::from(CUE_LEAD.load(std::sync::atomic::Ordering::Relaxed))));
        }
    }
}

/// What the sound card is and can do, for the `audio` command: every playback node, what it takes, and the setup
/// r3cui would play in.
pub(crate) fn report() -> serde_json::Value {
    use serde_json::json;
    let read = |path: &str| std::fs::read_to_string(path).map_err(|e| e.to_string());
    let nodes = match alsa::nodes() {
        Ok(nodes) => nodes,
        Err(e) => return json!({ "error": format!("no /dev/snd: {e}") }),
    };
    let cards: Vec<_> = nodes
        .iter()
        .map(|node| match alsa::abilities(node) {
            Ok(a) => {
                let setup = alsa::Pcm::open(node, &rates()).map(|p| p.setup);
                json!({
                    "node": node, "name": a.name, "formats": a.formats, "channels": [a.channels.0, a.channels.1], "rates": [a.rates.0, a.rates.1],
                    "setup": setup.as_ref().map_or_else(|e| json!({ "error": e.to_string() }), |s| json!({ "format": format!("{:?}", s.format), "channels": s.channels, "rate": s.rate, "buffer": s.buffer })),
                })
            }
            Err(e) => json!({ "node": node, "error": e.to_string() }),
        })
        .collect();
    let mixers: Vec<_> = std::fs::read_dir("/dev/snd")
        .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("control")).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .map(|node| match alsa::controls(&node) {
            Ok(controls) => {
                let controls: Vec<_> = controls.iter().map(|c| json!({ "name": c.name, "values": c.values, "range": c.range.map(|(lo, hi)| [lo, hi]), "items": c.items })).collect();
                json!({ "node": node, "controls": controls })
            }
            Err(e) => json!({ "node": node, "error": e.to_string() }),
        })
        .collect();
    let all: Vec<String> = std::fs::read_dir("/dev/snd").map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    json!({ "dev_snd": all, "playback": cards, "mixers": mixers, "proc_cards": read("/proc/asound/cards").unwrap_or_else(|e| e), "proc_pcm": read("/proc/asound/pcm").unwrap_or_else(|e| e) })
}

/// The silence before a sweep, so what the card does as it starts is heard apart from the tone.
pub(crate) const SWEEP_LEAD: Duration = Duration::from_millis(400);

/// A tone that climbs from 300 Hz to 7 kHz, each octave given the same time, for hearing what the speaker does
/// across its range. It comes up and dies away gently.
fn sweep(length: Duration) -> Clip {
    const FROM: f64 = 300.0;
    const TO: f64 = 7000.0;
    let count = (length.as_secs_f64() * f64::from(RATE)) as usize;
    let edge = (RATE / 20) as usize;
    let mut phase = 0.0_f64;
    let samples = (0..count)
        .map(|n| {
            let freq = FROM * (TO / FROM).powf(n as f64 / count.max(1) as f64);
            phase += std::f64::consts::TAU * freq / f64::from(RATE);
            let fade = (n.min(count - n) as f64 / edge as f64).min(1.0);
            (phase.sin() * fade * f64::from(i16::MAX)) as i16
        })
        .collect();
    Clip { rate: RATE, samples }
}

pub fn backend() -> Box<dyn Backend> {
    #[cfg(feature = "device")]
    {
        Box::new(Card)
    }
    #[cfg(not(feature = "device"))]
    {
        if std::env::var_os("R3CUI_ALSA").is_some() {
            return Box::new(Card);
        }
        Box::new(Aplay { missing: false })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wav_is_read_as_its_samples_at_its_rate() {
        for (set, sound) in Set::ALL.into_iter().flat_map(|set| Sound::ALL.map(|sound| (set, sound))) {
            let c = clip(sound.wav(set)).unwrap();
            assert_eq!(c.rate, RATE);
            assert_eq!(c.samples.len(), (sound.wav(set).len() - 44) / 2);
            assert_eq!(Sound::from_name(sound.name()), Some(sound));
        }
        assert_eq!(clip(b"not a wav"), None);
    }

    #[test]
    fn frames_are_at_the_cards_rate_in_each_channel_with_a_silent_tail() {
        let clip = Clip { rate: 16_000, samples: vec![1000; 160] };
        let setup = alsa::Setup { format: alsa::Format::S16, channels: 2, rate: 48_000, buffer: 0 };
        let out = frames(&clip, 0.5, setup, Duration::ZERO);
        let tail = 48_000 * 30 / 1000;
        assert_eq!(out.len(), (480 + tail) * 2 * 2, "three times the samples, twice over, then the tail");
        let at = |n: usize| i16::from_le_bytes([out[n * 2], out[n * 2 + 1]]);
        assert_eq!((at(0), at(1), at(200)), (500, 500, 500), "half the volume, both channels the same");
        assert_eq!(at(480 * 2 + 10), 0);
        let wide = frames(&clip, 1.0, alsa::Setup { format: alsa::Format::S32, channels: 1, rate: 16_000, buffer: 0 }, Duration::from_millis(10));
        assert_eq!((i32::from_le_bytes(wide[..4].try_into().unwrap()), i32::from_le_bytes(wide[640..644].try_into().unwrap())), (0, 1000 << 16), "silence leads");
    }

    #[cfg(not(feature = "device"))]
    #[test]
    fn volume_scales_samples_not_the_header() {
        let wav = Sound::Confirm.wav(Set::default());
        let half = scaled(wav, 0.5);
        assert_eq!(wav.len(), half.len());
        assert_eq!(&wav[..44], &half[..44]);
        let peak = |w: &[u8]| w[44..].as_chunks::<2>().0.iter().map(|p| i16::from_le_bytes(*p).unsigned_abs()).max().unwrap();
        assert!(peak(&half) <= peak(wav) / 2 + 1 && peak(&half) > 0);
        assert_eq!(peak(&scaled(wav, 0.0)), 0);
    }
}
