use super::cue::{Cue, Strength};
use super::worker::{play, play_at, raw, stop};
use crate::hardware::audio::{self, Set, Sound, Source};
use std::time::Duration;

/// State behind the Feedback lab: a main screen and three sub-screens.
pub(crate) struct Lab {
    screen: LabScreen,
    strength: Option<Strength>,
    buzzing: bool,
    raw: u8,
    /// Places in `VOLUMES` and `LEADS`: how loud the Sounds screen plays, and after how much silence.
    volume: usize,
    lead: usize,
}

impl Default for Lab {
    fn default() -> Self {
        Self { screen: LabScreen::Main, strength: None, buzzing: false, raw: 1, volume: VOLUMES.len() - 1, lead: LEADS.iter().position(|ms| *ms == u64::from(audio::CUE_LEAD_MS)).unwrap_or(0) }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum LabScreen {
    #[default]
    Main,
    Patterns,
    Raw,
    Sounds,
}

/// One lab row: label, second line, value on the right, and whether it opens a screen.
pub(crate) struct LabRow {
    pub(crate) label: String,
    pub(crate) detail: String,
    pub(crate) value: String,
    pub(crate) opens: bool,
}

fn row(label: &str, detail: &str, value: &str, opens: bool) -> LabRow {
    LabRow { label: label.into(), detail: detail.into(), value: value.into(), opens }
}

const ROM_EFFECTS: i32 = 123;

/// The Sounds screen's rows after the sounds themselves.
const SOUND_SET_ROW: usize = Sound::ALL.len();
const SOUND_VOLUME_ROW: usize = SOUND_SET_ROW + 1;
const SOUND_LEAD_ROW: usize = SOUND_VOLUME_ROW + 1;
const SOUND_SWEEP_ROW: usize = SOUND_LEAD_ROW + 1;
const SOUND_MIDI_ROW: usize = SOUND_SWEEP_ROW + 1;
const SOUND_STOP_ROW: usize = SOUND_MIDI_ROW + 1;
/// What the volume row steps through, out of 100.
const VOLUMES: [u8; 4] = [25, 50, 75, 100];
/// What the silence row steps through, in milliseconds.
const LEADS: [u64; 7] = [0, 20, 50, 100, audio::CUE_LEAD_MS as u64, 200, 400];
const SWEEP: Duration = Duration::from_secs(4);
/// A sweep is long and steady, so it is played no louder than this of the screen's volume.
const SWEEP_LEVEL: f32 = 0.5;
/// The main screen's row that opens the Sounds screen.
const SOUNDS_ROW: usize = 4;

impl Sound {
    /// Where the remote uses this sound.
    fn purpose(self) -> &'static str {
        match self {
            Self::Confirm => "OK, choosing a row",
            Self::Success => "A hold completed",
            Self::Error => "Something failed (not used yet)",
        }
    }
}

fn capitalised(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

/// The cues the remote itself uses, in the order the Patterns screen lists them.
const UI_CUES: [Cue; 11] =
    [Cue::Tap, Cue::Volume, Cue::Tick, Cue::Select, Cue::Back, Cue::Limit, Cue::Success, Cue::Error, Cue::HoldRamp, Cue::HoldComplete, Cue::Rumble];
/// Named effects with no place in the UI yet, to feel on the Raw effects screen.
const EXTRA_CUES: [Cue; 6] = [Cue::Alert, Cue::LongBuzz, Cue::RampUp, Cue::RampDown, Cue::Triple, Cue::Double];

impl Cue {
    /// Where the remote uses this cue.
    fn purpose(self) -> &'static str {
        match self {
            Self::Tap => "Arriving on a new page",
            Self::Volume => "Every volume change",
            Self::Tick => "Not used now",
            Self::Select => "OK, choosing a row, slider double tap",
            Self::Back => "Not used now",
            Self::Limit => "Slider at silence or the volume limit",
            Self::Success => "Power hold completed",
            Self::Error => "Something failed (not used yet)",
            Self::HoldRamp => "Holding Home",
            Self::HoldComplete => "Home hold completed",
            Self::Rumble => "Holding power",
            _ => "",
        }
    }
}

impl Lab {
    pub(crate) fn title(&self) -> &'static str {
        match self.screen {
            LabScreen::Main => "Feedback lab",
            LabScreen::Patterns => "Patterns",
            LabScreen::Raw => "Raw effects",
            LabScreen::Sounds => "Sounds",
        }
    }

    pub(crate) fn rows(&self) -> Vec<LabRow> {
        let strength = self.strength.map_or("As designed", Strength::name);
        match self.screen {
            LabScreen::Main => vec![
                row("Patterns", "Play each cue the remote uses", "", true),
                row("Strength", "Only on this page", strength, false),
                row("Constant buzz", "Select to start or stop", if self.buzzing { "On" } else { "Off" }, false),
                row("Raw effects", "Every motor effect, by number", "", true),
                row("Sounds", "Play each sound, and a sweep", "", true),
            ],
            LabScreen::Patterns => UI_CUES
                .iter()
                .map(|c| {
                    let shown = self.strength.unwrap_or(c.spec().strength);
                    row(c.name(), c.purpose(), shown.name(), false)
                })
                .collect(),
            LabScreen::Raw => {
                let mut rows = vec![
                    row(&format!("Play effect {}", self.raw), "Select to feel it", "", false),
                    row("Next", "", &format!("{}", self.step(1)), false),
                    row("Previous", "", &format!("{}", self.step(-1)), false),
                    row("Skip ahead 10", "", &format!("{}", self.step(10)), false),
                ];
                rows.extend(EXTRA_CUES.iter().map(|c| row(c.name(), "", "", false)));
                rows
            }
            LabScreen::Sounds => self.sound_rows(),
        }
    }

    fn sound_volume(&self) -> f32 {
        f32::from(VOLUMES[self.volume]) / 100.0
    }

    fn sound_lead(&self) -> Duration {
        Duration::from_millis(LEADS[self.lead])
    }

    fn sound_rows(&self) -> Vec<LabRow> {
        let mut rows: Vec<LabRow> = Sound::ALL.iter().map(|s| row(&capitalised(s.name()), s.purpose(), "", false)).collect();
        let lead = match LEADS[self.lead] {
            0 => "None".to_string(),
            ms => format!("{ms} ms"),
        };
        rows.push(row("Sound set", "Everywhere, until restart", audio::set().name(), false));
        rows.push(row("Volume", "Only on this page", &format!("{}%", VOLUMES[self.volume]), false));
        rows.push(row("Silence first", "Before every sound, until restart", &lead, false));
        rows.push(row("Sweep", "300 Hz to 7 kHz, at half this volume", "", false));
        rows.push(row("MIDI file", "The one last sent from the Sound web page", "", false));
        rows.push(row("Stop", "", "", false));
        rows
    }

    fn step(&self, by: i32) -> u8 {
        ((self.raw as i32 - 1 + by).rem_euclid(ROM_EFFECTS) + 1) as u8
    }

    /// Back from a sub-screen to the main one, returning the row to focus there (the row that
    /// opened it); `None` when already on the main screen.
    pub(crate) fn back(&mut self) -> Option<usize> {
        let focus = match self.screen {
            LabScreen::Main => return None,
            LabScreen::Patterns => 0,
            LabScreen::Raw => 3,
            LabScreen::Sounds => SOUNDS_ROW,
        };
        self.screen = LabScreen::Main;
        Some(focus)
    }

    /// Returns true when the screen changed.
    pub(crate) fn pick(&mut self, row: usize) -> bool {
        match self.screen {
            LabScreen::Main => match row {
                0 => {
                    self.screen = LabScreen::Patterns;
                    return true;
                }
                1 => {
                    self.strength = match self.strength {
                        None => Some(Strength::Soft),
                        Some(Strength::Soft) => Some(Strength::Medium),
                        Some(Strength::Medium) => Some(Strength::Strong),
                        Some(Strength::Strong) => None,
                    };
                    if let Some(s) = self.strength {
                        play_at(Cue::Select, s);
                    }
                }
                2 => {
                    self.buzzing = !self.buzzing;
                    if self.buzzing {
                        self.play(Cue::Rumble);
                    } else {
                        stop();
                    }
                }
                3 => {
                    self.screen = LabScreen::Raw;
                    return true;
                }
                SOUNDS_ROW => {
                    self.screen = LabScreen::Sounds;
                    return true;
                }
                _ => {}
            },
            LabScreen::Patterns => {
                if let Some(cue) = UI_CUES.get(row) {
                    self.play(*cue);
                }
            }
            LabScreen::Sounds => match row {
                SOUND_SET_ROW => {
                    let at = Set::ALL.iter().position(|s| *s == audio::set()).unwrap_or(0);
                    audio::use_set(Set::ALL[(at + 1) % Set::ALL.len()]);
                    audio::start(Source::Sound(Sound::Confirm), self.sound_volume(), self.sound_lead());
                }
                SOUND_VOLUME_ROW => {
                    self.volume = (self.volume + 1) % VOLUMES.len();
                    audio::start(Source::Sound(Sound::Confirm), self.sound_volume(), self.sound_lead());
                }
                SOUND_LEAD_ROW => {
                    self.lead = (self.lead + 1) % LEADS.len();
                    audio::set_cue_lead(self.sound_lead());
                    audio::start(Source::Sound(Sound::Confirm), self.sound_volume(), self.sound_lead());
                }
                SOUND_SWEEP_ROW => audio::start(Source::Sweep(SWEEP), self.sound_volume() * SWEEP_LEVEL, self.sound_lead()),
                SOUND_MIDI_ROW => {
                    audio::replay(self.sound_volume());
                }
                SOUND_STOP_ROW => {
                    let _ = audio::stop();
                }
                n => {
                    if let Some(sound) = Sound::ALL.get(n) {
                        audio::start(Source::Sound(*sound), self.sound_volume(), self.sound_lead());
                    }
                }
            },
            LabScreen::Raw => match row {
                0 => raw(self.raw),
                1 => {
                    self.raw = self.step(1);
                    raw(self.raw);
                }
                2 => {
                    self.raw = self.step(-1);
                    raw(self.raw);
                }
                3 => {
                    self.raw = self.step(10);
                    raw(self.raw);
                }
                n => {
                    if let Some(cue) = EXTRA_CUES.get(n - 4) {
                        self.play(*cue);
                    }
                }
            },
        }
        false
    }

    fn play(&self, cue: Cue) {
        match self.strength {
            Some(s) => play_at(cue, s),
            None => play(cue),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lab_screens_open_and_go_back() {
        let mut lab = Lab::default();
        assert_eq!(lab.rows().len(), 5);
        assert!(!lab.pick(1));
        assert_eq!(lab.rows()[1].value, "Soft");
        assert!(lab.pick(0));
        assert_eq!(lab.title(), "Patterns");
        assert_eq!(lab.rows().len(), UI_CUES.len());
        assert_eq!(lab.rows()[0].value, "Soft");
        assert_eq!(lab.back(), Some(0));
        assert!(lab.pick(3));
        assert_eq!(lab.rows()[1].value, "2");
        lab.pick(2);
        assert_eq!(lab.rows()[0].label, "Play effect 123");
        assert_eq!(lab.back(), Some(3));
        assert!(lab.pick(SOUNDS_ROW));
        let labels: Vec<String> = lab.rows().into_iter().map(|r| r.label).collect();
        assert_eq!(labels, ["Confirm", "Success", "Error", "Sound set", "Volume", "Silence first", "Sweep", "MIDI file", "Stop"]);
        assert_eq!((lab.rows()[SOUND_VOLUME_ROW].value.as_str(), lab.rows()[SOUND_LEAD_ROW].value.as_str()), ("100%", "125 ms"));
        assert_eq!(lab.back(), Some(SOUNDS_ROW));
        assert_eq!(lab.back(), None);
    }
}
