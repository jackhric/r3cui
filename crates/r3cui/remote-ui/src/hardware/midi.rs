//! Plays a Standard MIDI File as samples, for trying music on the remote's speaker: every note in one plain voice
//! rich enough in overtones that a bass line is heard on a speaker too small for its fundamentals, and the drum
//! channel as bursts of noise. Instruments, bends and controllers are not read.

use std::time::Duration;

/// A file rendered: one channel of samples at the rate asked for.
#[derive(Debug)]
pub(crate) struct Song {
    pub samples: Vec<i16>,
    pub notes: usize,
    pub length: Duration,
}

/// Longer than this is refused: a slip of a file would fill the memory.
const LONGEST: f64 = 8.0 * 60.0;
const MOST_NOTES: usize = 40_000;
/// The channel General MIDI keeps for drums, counted from 0.
const DRUMS: u8 = 9;
/// Nothing is made this near half the rate or over it.
const TOP: f64 = 7000.0;
/// How long a note takes to come up, to fall to its held level, and to die away once let go.
const ATTACK: f64 = 0.008;
const DECAY: f64 = 0.15;
const RELEASE: f64 = 0.06;
const HELD: f32 = 0.7;
/// The level the loudest sample is brought to.
const PEAK: f32 = 0.9;

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self.at.checked_add(n).filter(|end| *end <= self.data.len()).ok_or("the file ends early")?;
        let slice = &self.data[self.at..end];
        self.at = end;
        Ok(slice)
    }

    fn byte(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn number(&mut self, bytes: usize) -> Result<u32, String> {
        Ok(self.take(bytes)?.iter().fold(0, |n, b| (n << 8) | u32::from(*b)))
    }

    /// A length as MIDI writes it: seven bits to a byte, the top bit set on all but the last.
    fn varied(&mut self) -> Result<u32, String> {
        let mut n = 0u32;
        for _ in 0..4 {
            let b = self.byte()?;
            n = (n << 7) | u32::from(b & 0x7F);
            if b & 0x80 == 0 {
                return Ok(n);
            }
        }
        Err("a length runs on too long".into())
    }

    fn done(&self) -> bool {
        self.at >= self.data.len()
    }
}

#[derive(Clone, Copy)]
enum Event {
    /// Microseconds to a quarter note from here on.
    Tempo(u32),
    On { channel: u8, key: u8, velocity: u8 },
    Off { channel: u8, key: u8 },
}

struct Note {
    start: f64,
    end: f64,
    channel: u8,
    key: u8,
    velocity: u8,
}

/// Every tempo change and note of the file, with the tick it falls on, and the ticks to a quarter note.
fn events(file: &[u8]) -> Result<(Vec<(u64, Event)>, u32), String> {
    let mut r = Reader { data: file, at: 0 };
    if r.take(4)? != b"MThd" {
        return Err("not a MIDI file".into());
    }
    let header = r.number(4)? as usize;
    let (_format, tracks, division) = (r.number(2)?, r.number(2)?, r.number(2)?);
    r.take(header.saturating_sub(6))?;
    if division & 0x8000 != 0 || division == 0 {
        return Err("the file keeps time in film frames, which is not read".into());
    }
    let mut all = Vec::new();
    for _ in 0..tracks {
        if r.done() {
            break;
        }
        let id = r.take(4)?;
        let length = r.number(4)? as usize;
        let mut t = Reader { data: r.take(length)?, at: 0 };
        if id != b"MTrk" {
            continue;
        }
        let (mut tick, mut status) = (0u64, 0u8);
        while !t.done() {
            tick += u64::from(t.varied()?);
            let mut first = t.byte()?;
            if first & 0x80 != 0 {
                status = first;
                if status < 0xF0 {
                    first = t.byte()?;
                }
            }
            let channel = status & 0x0F;
            match status {
                0xFF => {
                    let kind = t.byte()?;
                    let length = t.varied()? as usize;
                    let data = t.take(length)?;
                    if kind == 0x51 && data.len() == 3 {
                        all.push((tick, Event::Tempo(data.iter().fold(0, |n, b| (n << 8) | u32::from(*b)))));
                    }
                }
                0xF0 | 0xF7 => {
                    let length = t.varied()? as usize;
                    t.take(length)?;
                }
                0x80..=0x8F => {
                    t.byte()?;
                    all.push((tick, Event::Off { channel, key: first }));
                }
                0x90..=0x9F => {
                    let velocity = t.byte()?;
                    all.push((tick, if velocity == 0 { Event::Off { channel, key: first } } else { Event::On { channel, key: first, velocity } }));
                }
                0xA0..=0xBF | 0xE0..=0xEF => {
                    t.byte()?;
                }
                0xC0..=0xDF => {}
                _ => return Err("the file has an event that is not read".into()),
            }
        }
    }
    // Tracks run side by side: in time order, a tempo change before the notes on its tick.
    all.sort_by_key(|(tick, event)| (*tick, !matches!(event, Event::Tempo(_))));
    Ok((all, division))
}

fn notes(events: &[(u64, Event)], division: u32) -> Result<Vec<Note>, String> {
    let (mut tick, mut time, mut tempo) = (0u64, 0f64, 500_000u32);
    let mut held: Vec<(u8, u8, f64, u8)> = Vec::new();
    let mut notes = Vec::new();
    for (at, event) in events {
        time += (at - tick) as f64 * f64::from(tempo) / f64::from(division) / 1e6;
        tick = *at;
        if time > LONGEST {
            return Err("the file is over eight minutes long".into());
        }
        match *event {
            Event::Tempo(t) => tempo = t.max(1),
            Event::On { channel, key, velocity } => held.push((channel, key, time, velocity)),
            Event::Off { channel, key } => {
                if let Some(i) = held.iter().position(|h| (h.0, h.1) == (channel, key)) {
                    let (_, _, start, velocity) = held.swap_remove(i);
                    notes.push(Note { start, end: time, channel, key, velocity });
                }
            }
        }
    }
    notes.extend(held.into_iter().map(|(channel, key, start, velocity)| Note { start, end: time, channel, key, velocity }));
    if notes.len() > MOST_NOTES {
        return Err("the file has too many notes".into());
    }
    Ok(notes)
}

const TABLE: usize = 1024;

fn sines() -> Vec<f32> {
    (0..TABLE).map(|i| (std::f64::consts::TAU * i as f64 / TABLE as f64).sin() as f32).collect()
}

/// Adds one note to `out`: its pitch and the overtones under `TOP`, each quieter than the last; more of them for a
/// low note, which is all a small speaker gives of it.
fn voice(out: &mut [f32], note: &Note, rate: f64, sines: &[f32]) {
    let pitch = 440.0 * 2f64.powf((f64::from(note.key) - 69.0) / 12.0);
    let overtones = ((TOP / pitch) as u32).clamp(0, if pitch < 250.0 { 8 } else { 4 });
    if overtones == 0 {
        return;
    }
    let level = (f32::from(note.velocity) / 127.0).powf(1.5) * 0.25;
    let step = (pitch / rate * f64::from(u32::MAX)) as u32;
    let first = (note.start * rate) as usize;
    let let_go = ((note.end - note.start).max(0.02) * rate) as usize;
    let count = let_go + (RELEASE * rate) as usize;
    let (attack, decay, release) = ((ATTACK * rate) as f32, (DECAY * rate) as f32, (RELEASE * rate) as f32);
    let mut phase = 0u32;
    for (n, sample) in out.iter_mut().skip(first).take(count).enumerate() {
        let i = n as f32;
        let shape = if i < attack { i / attack } else { HELD + (1.0 - HELD) * (1.0 - ((i - attack) / decay).min(1.0)) };
        let fade = if n > let_go { 1.0 - (n - let_go) as f32 / release } else { 1.0 };
        let mut s = 0.0;
        for k in 1..=overtones {
            s += sines[(phase.wrapping_mul(k) >> 22) as usize] / k as f32;
        }
        *sample += s * shape * fade * level;
        phase = phase.wrapping_add(step);
    }
}

/// Adds a drum hit: noise that dies away, sooner for the ones that are short in life.
fn drum(out: &mut [f32], note: &Note, rate: f64) {
    let ring = match note.key {
        // Cymbals.
        49 | 51 | 52 | 55 | 57 | 59 => 0.25,
        // Snares, claps and the open hat.
        38..=40 | 46 => 0.09,
        _ => 0.035,
    };
    let level = f32::from(note.velocity) / 127.0 * 0.18;
    let first = (note.start * rate) as usize;
    let count = (ring * 4.0 * rate) as usize;
    let mut seed = 0x9E37_79B9u32 ^ (first as u32);
    for (n, sample) in out.iter_mut().skip(first).take(count).enumerate() {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = (seed >> 8) as f32 / (1u32 << 23) as f32 - 1.0;
        *sample += noise * level * (-(n as f64 / rate / ring) as f32).exp();
    }
}

/// The file as samples at `rate`.
pub(crate) fn render(file: &[u8], rate: u32) -> Result<Song, String> {
    let (events, division) = events(file)?;
    let notes = notes(&events, division)?;
    if notes.is_empty() {
        return Err("the file has no notes".into());
    }
    let rate_f = f64::from(rate);
    let end = notes.iter().map(|n| n.end).fold(0.0, f64::max) + 0.4;
    let mut mix = vec![0f32; (end * rate_f) as usize];
    let sines = sines();
    for note in &notes {
        if note.channel == DRUMS {
            drum(&mut mix, note, rate_f);
        } else {
            voice(&mut mix, note, rate_f, &sines);
        }
    }
    let top = mix.iter().fold(0f32, |m, s| m.max(s.abs())).max(1e-6);
    let samples = mix.iter().map(|s| (s / top * PEAK * f32::from(i16::MAX)) as i16).collect();
    Ok(Song { samples, notes: notes.len(), length: Duration::from_secs_f64(end) })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A one-track file: 96 ticks to the quarter, then `track`.
    fn file(track: &[u8]) -> Vec<u8> {
        let mut f = b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk".to_vec();
        f.extend_from_slice(&(track.len() as u32).to_be_bytes());
        f.extend_from_slice(track);
        f
    }

    #[test]
    fn a_note_lasts_as_long_as_the_tempo_says() {
        // Tempo 1 s to the quarter; A4 on, a quarter later off (as a note-on of no velocity, by running status).
        let track = [0, 0xFF, 0x51, 3, 0x0F, 0x42, 0x40, 0, 0x90, 69, 100, 0x60, 69, 0, 0, 0xFF, 0x2F, 0];
        let (events, division) = events(&file(&track)).unwrap();
        let notes = notes(&events, division).unwrap();
        assert_eq!(notes.len(), 1);
        assert!((notes[0].end - notes[0].start - 1.0).abs() < 1e-9);
        let song = render(&file(&track), 16_000).unwrap();
        assert_eq!((song.notes, song.samples.len()), (1, 22_400));
        let peak = |range: std::ops::Range<usize>| song.samples[range].iter().map(|s| s.unsigned_abs()).max().unwrap();
        assert!(peak(0..8000) > 20_000 && peak(18_000..22_400) == 0, "sounding while held, silent once let go");
    }

    #[test]
    fn what_is_not_music_is_refused() {
        assert!(render(b"RIFF....WAVE", 16_000).is_err());
        assert!(render(&file(&[0, 0xFF, 0x2F, 0]), 16_000).is_err_and(|e| e.contains("no notes")));
        assert!(render(&file(&[0, 0x90, 60]), 16_000).is_err_and(|e| e.contains("ends early")));
    }
}
