//! Every command, once: its name, arguments, summary and where it may run. The parser, `help` and the examples the
//! tests check all read this table; the match in `Command::kind` and the `kinds!` list keep it complete.

use super::{Command, Key, Kind, Point, DEFAULT_SWIPE};
use crate::app::flags::Flag;
use crate::hardware::audio::Sound;
use crate::view::screen::{page_by_name, page_names};
use crate::InputKind;
use r3ctl::{HardKey, HelpEntry};
use std::ops::RangeInclusive;
use std::str::FromStr;
use std::time::Duration;

/// Where a line is being run.
#[cfg_attr(not(feature = "preview"), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    /// A steps file, played by r3cui itself.
    Local,
    /// A client of the remote control.
    Network,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    Both,
    /// Meaningful only in a steps file: it reads this machine's files, writes pictures into `--out` or ends the run.
    Local,
    /// Answers a client; a steps file has nobody to answer.
    Network,
}

impl Scope {
    fn allows(self, place: Place) -> bool {
        matches!((self, place), (Self::Both, _) | (Self::Local, Place::Local) | (Self::Network, Place::Network))
    }
}

struct Entry {
    kind: Kind,
    name: &'static str,
    args: &'static str,
    summary: &'static str,
    scope: Scope,
    example: &'static str,
    /// The values the first argument takes, when it is a choice.
    choices: fn() -> Vec<String>,
    parse: fn(&str) -> Result<Command, String>,
}

const KEYBOARDS: [(&str, InputKind); 4] = [("password", InputKind::Password), ("url", InputKind::Url), ("email", InputKind::Email), ("text", InputKind::Text)];

fn no_choices() -> Vec<String> {
    Vec::new()
}

fn keys() -> Vec<String> {
    HardKey::ALL.map(HardKey::name).into()
}

fn pages() -> Vec<String> {
    page_names().map(str::to_owned).collect()
}

fn keyboards() -> Vec<String> {
    KEYBOARDS.map(|(name, _)| name.to_owned()).into()
}

fn flags() -> Vec<String> {
    Flag::ALL.map(|f| f.name().to_owned()).into()
}

fn sounds() -> Vec<String> {
    Sound::ALL.map(|s| s.name().to_owned()).into()
}

/// A sound, and how loud out of 100: full unless told.
fn sound(rest: &str) -> Result<Command, String> {
    let words = words(rest, 1..=3)?;
    let sound = Sound::from_name(words[0]).ok_or_else(|| format!("no sound {:?}; sounds: {}", words[0], sounds().join(" ")))?;
    let lead = words.get(2).map_or(Ok(Duration::ZERO), |w| millis(w))?;
    Ok(Command::Sound(sound, percent(words.get(1).copied(), 100)?, lead))
}

/// A volume out of 100 as 0 to 1; `unless` when none is given.
fn percent(word: Option<&str>, unless: u8) -> Result<f32, String> {
    let percent: u8 = word.map_or(Ok(unless), |w| number(w, "volume"))?;
    Ok(f32::from(percent.min(100)) / 100.0)
}

/// The climbing tone: quiet and four seconds unless told, and never longer than ten.
fn sweep(rest: &str) -> Result<Command, String> {
    let words = words(rest, 0..=2)?;
    let length = words.get(1).map_or(Ok(Duration::from_secs(4)), |w| millis(w))?;
    Ok(Command::Sweep(percent(words.first().copied(), 25)?, length.min(Duration::from_secs(10))))
}

/// Nothing, or a flag and what to set it to.
fn flag(rest: &str) -> Result<Command, String> {
    let words = words(rest, 0..=2)?;
    let [name, to] = words[..] else {
        return if words.is_empty() { Ok(Command::Flag(None)) } else { Err("too few arguments".into()) };
    };
    let flag = Flag::from_name(name).ok_or_else(|| format!("no flag {name:?}; flags: {}", flags().join(" ")))?;
    Ok(Command::Flag(Some((flag, on_off(to)?))))
}

fn on_off(word: &str) -> Result<bool, String> {
    match word {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err(format!("{word:?} is neither on nor off")),
    }
}

fn switches() -> Vec<String> {
    ["on", "off"].map(str::to_owned).into()
}

fn words(rest: &str, count: RangeInclusive<usize>) -> Result<Vec<&str>, String> {
    let words: Vec<&str> = rest.split_whitespace().collect();
    match words.len() {
        n if n < *count.start() => Err("too few arguments".into()),
        n if n > *count.end() => Err("too many arguments".into()),
        _ => Ok(words),
    }
}

fn number<T: FromStr>(word: &str, what: &str) -> Result<T, String> {
    word.parse().map_err(|_| format!("{what} {word:?} is not a number"))
}

fn millis(word: &str) -> Result<Duration, String> {
    number(word, "milliseconds").map(Duration::from_millis)
}

fn key(word: &str) -> Result<Key, String> {
    Key::from_name(word).ok_or_else(|| format!("no key {word:?}; keys: {}", keys().join(" ")))
}

fn point(x: &str, y: &str) -> Result<Point, String> {
    Ok(Point { x: number(x, "x")?, y: number(y, "y")? })
}

/// The rest of the line as it is, for what may hold spaces.
fn text(rest: &str) -> Result<String, String> {
    if rest.is_empty() {
        return Err("too few arguments".into());
    }
    Ok(rest.to_owned())
}

fn none(rest: &str, command: Command) -> Result<Command, String> {
    words(rest, 0..=0).map(|_| command)
}

const TABLE: &[Entry] = &[
    Entry {
        kind: Kind::Wait,
        name: "wait",
        args: "<ms>",
        summary: "Do nothing for this long.",
        scope: Scope::Both,
        example: "wait 800",
        choices: no_choices,
        parse: |rest| Ok(Command::Wait(millis(words(rest, 1..=1)?[0])?)),
    },
    Entry {
        kind: Kind::Tap,
        name: "key",
        args: "<key>",
        summary: "Tap a hard key: press it and let go.",
        scope: Scope::Both,
        example: "key ok",
        choices: keys,
        parse: |rest| Ok(Command::Tap(key(words(rest, 1..=1)?[0])?)),
    },
    Entry {
        kind: Kind::Hold,
        name: "hold",
        args: "<key> <ms>",
        summary: "Press a hard key, hold it this long, let go. Timed on the remote, so the network cannot shorten it.",
        scope: Scope::Both,
        example: "hold home 900",
        choices: keys,
        parse: |rest| {
            let w = words(rest, 2..=2)?;
            Ok(Command::Hold(key(w[0])?, millis(w[1])?))
        },
    },
    Entry {
        kind: Kind::Press,
        name: "press",
        args: "<key>",
        summary: "Press a hard key and keep it down until `release`.",
        scope: Scope::Both,
        example: "press voice",
        choices: keys,
        parse: |rest| Ok(Command::Press(key(words(rest, 1..=1)?[0])?)),
    },
    Entry {
        kind: Kind::Release,
        name: "release",
        args: "<key>",
        summary: "Let go of a hard key pressed with `press`.",
        scope: Scope::Both,
        example: "release voice",
        choices: keys,
        parse: |rest| Ok(Command::Release(key(words(rest, 1..=1)?[0])?)),
    },
    Entry {
        kind: Kind::Touch,
        name: "touch",
        args: "<x> <y>",
        summary: "Tap the screen (480 by 800, portrait).",
        scope: Scope::Both,
        example: "touch 435 32",
        choices: no_choices,
        parse: |rest| {
            let w = words(rest, 2..=2)?;
            Ok(Command::Touch(point(w[0], w[1])?))
        },
    },
    Entry {
        kind: Kind::Swipe,
        name: "swipe",
        args: "<x> <y> <x> <y> [ms]",
        summary: "Drag a finger across the screen, 250 ms unless told.",
        scope: Scope::Both,
        example: "swipe 240 600 240 200 300",
        choices: no_choices,
        parse: |rest| {
            let w = words(rest, 4..=5)?;
            let time = w.get(4).map_or(Ok(DEFAULT_SWIPE), |ms| millis(ms))?;
            Ok(Command::Swipe { from: point(w[0], w[1])?, to: point(w[2], w[3])?, time })
        },
    },
    Entry {
        kind: Kind::Slide,
        name: "slide",
        args: "<steps>",
        summary: "Move a finger along the touch slider: positive steps up, negative down.",
        scope: Scope::Both,
        example: "slide -3",
        choices: no_choices,
        parse: |rest| Ok(Command::Slide(number(words(rest, 1..=1)?[0], "steps")?)),
    },
    Entry {
        kind: Kind::Type,
        name: "type",
        args: "<text>",
        summary: "Tap text out on the on-screen keyboard, a key at a time.",
        scope: Scope::Both,
        example: "type hunter2",
        choices: no_choices,
        parse: |rest| Ok(Command::Type(text(rest)?)),
    },
    Entry {
        kind: Kind::KbTap,
        name: "kbtap",
        args: "<label>",
        summary: "Tap one on-screen keyboard key by its label.",
        scope: Scope::Both,
        example: "kbtap Done",
        choices: no_choices,
        parse: |rest| Ok(Command::KbTap(text(rest)?)),
    },
    Entry {
        kind: Kind::TypeFile,
        name: "type-file",
        args: "<path>",
        summary: "Type the text of a file, read when the step comes: a code that exists only once the app runs.",
        scope: Scope::Local,
        example: "type-file code.txt",
        choices: no_choices,
        parse: |rest| Ok(Command::TypeFile(text(rest)?.into())),
    },
    Entry {
        kind: Kind::Page,
        name: "page",
        args: "<name>",
        summary: "Go to a page, as a tap on its button would. The onboarding page begins the tour.",
        scope: Scope::Both,
        example: "page menu",
        choices: pages,
        parse: |rest| {
            let name = words(rest, 1..=1)?[0];
            page_by_name(name).map(Command::Page).ok_or_else(|| format!("no page {name:?}; pages: {}", pages().join(" ")))
        },
    },
    Entry {
        kind: Kind::Keyboard,
        name: "keyboard",
        args: "<kind>",
        summary: "Open the keyboard as a setup screen would for this kind of text, with made-up setup around it.",
        scope: Scope::Both,
        example: "keyboard url",
        choices: keyboards,
        parse: |rest| {
            let name = words(rest, 1..=1)?[0];
            KEYBOARDS.iter().find(|(n, _)| *n == name).map(|(_, kind)| Command::Keyboard(*kind)).ok_or_else(|| format!("no keyboard {name:?}; kinds: {}", keyboards().join(" ")))
        },
    },
    Entry {
        kind: Kind::Onboarding,
        name: "onboarding",
        args: "",
        summary: "Begin the first-run tour at its welcome; keys then walk it.",
        scope: Scope::Both,
        example: "onboarding",
        choices: no_choices,
        parse: |rest| none(rest, Command::Onboarding),
    },
    Entry {
        kind: Kind::Boot,
        name: "boot",
        args: "",
        summary: "Play the boot logo. Keys and touches do nothing until it has gone.",
        scope: Scope::Both,
        example: "boot",
        choices: no_choices,
        parse: |rest| none(rest, Command::Boot),
    },
    Entry {
        kind: Kind::Awake,
        name: "awake",
        args: "",
        summary: "Put away the charger card and the resting screen.",
        scope: Scope::Both,
        example: "awake",
        choices: no_choices,
        parse: |rest| none(rest, Command::Awake),
    },
    Entry {
        kind: Kind::Charger,
        name: "charger",
        args: "<on|off>",
        summary: "Show the screen the remote going on its charger or coming off it, until the remote next says otherwise.",
        scope: Scope::Both,
        example: "charger on",
        choices: switches,
        parse: |rest| words(rest, 1..=1).and_then(|w| on_off(w[0])).map(Command::Charger),
    },
    Entry {
        kind: Kind::State,
        name: "state",
        args: "",
        summary: "Where the remote is: page, focus, input, voice stage, battery.",
        scope: Scope::Network,
        example: "state",
        choices: no_choices,
        parse: |rest| none(rest, Command::State),
    },
    Entry {
        kind: Kind::Screenshot,
        name: "screenshot",
        args: "",
        summary: "A PNG of the screen, sent back to the client.",
        scope: Scope::Network,
        example: "screenshot",
        choices: no_choices,
        parse: |rest| none(rest, Command::Screenshot),
    },
    Entry {
        kind: Kind::Flag,
        name: "flag",
        args: "[name on|off]",
        summary: "What r3cui remembers between launches, after setting one: off, and the next launch shows the tour or the boot logo again.",
        scope: Scope::Network,
        example: "flag onboarding-seen off",
        choices: flags,
        parse: flag,
    },
    Entry {
        kind: Kind::Pin,
        name: "pin",
        args: "[digits]",
        summary: "The remote's web configurator PIN that r3cui keeps, after setting it to these four digits: it is used from the next time the web configurator is switched on.",
        scope: Scope::Network,
        example: "pin 4827",
        choices: no_choices,
        parse: |rest| Ok(Command::Pin(words(rest, 0..=1)?.first().map(|w| (*w).to_owned()))),
    },
    Entry {
        kind: Kind::Audio,
        name: "audio",
        args: "",
        summary: "What the sound card is: its playback nodes, what each takes, and the setup r3cui plays in.",
        scope: Scope::Network,
        example: "audio",
        choices: no_choices,
        parse: |rest| none(rest, Command::Audio),
    },
    Entry {
        kind: Kind::Sound,
        name: "sound",
        args: "<name> [volume] [ms]",
        summary: "Play one of r3cui's sounds now, at a volume out of 100 (full unless told), after this much silence (none unless told), whatever the sound setting says.",
        scope: Scope::Network,
        example: "sound confirm 50",
        choices: sounds,
        parse: sound,
    },
    Entry {
        kind: Kind::Sweep,
        name: "sweep",
        args: "[volume] [ms]",
        summary: "Play a tone climbing from 300 Hz to 7 kHz, at a volume out of 100 (25 unless told), over this long (4 s unless told).",
        scope: Scope::Network,
        example: "sweep 25 4000",
        choices: no_choices,
        parse: sweep,
    },
    Entry {
        kind: Kind::Snap,
        name: "snap",
        args: "<name>",
        summary: "Save a picture of the screen as <name>.png in `--out` (not when filming).",
        scope: Scope::Local,
        example: "snap inputs",
        choices: no_choices,
        parse: |rest| Ok(Command::Snap(words(rest, 1..=1)?[0].to_owned())),
    },
    Entry {
        kind: Kind::Quit,
        name: "quit",
        args: "",
        summary: "End the steps playback.",
        scope: Scope::Local,
        example: "quit",
        choices: no_choices,
        parse: |rest| none(rest, Command::Quit),
    },
];

/// The line as a command, if it is one that may run in this place.
pub(crate) fn parse(line: &str, place: Place) -> Result<Command, String> {
    let line = line.trim();
    let (name, rest) = line.split_once(char::is_whitespace).map_or((line, ""), |(n, r)| (n, r.trim()));
    let entry = TABLE.iter().find(|e| e.name == name).ok_or_else(|| format!("no command {name:?}; `help` lists them"))?;
    if !entry.scope.allows(place) {
        return Err(match entry.scope {
            Scope::Local => format!("{name} works only in a steps file, played by r3cui itself"),
            _ => format!("{name} works only over the network"),
        });
    }
    let command = (entry.parse)(rest).map_err(|e| format!("{name}: {e} (usage: {name} {})", entry.args))?;
    if place == Place::Network && command.presses_power() {
        return Err("power is a physical key: only a steps file presses it".into());
    }
    debug_assert_eq!(command.kind(), entry.kind, "{name} parses to another command");
    Ok(command)
}

/// What a client may run, for its `help` and completion.
pub(crate) fn help(place: Place) -> Vec<HelpEntry> {
    TABLE
        .iter()
        .filter(|e| e.scope.allows(place))
        .map(|e| HelpEntry { name: e.name.into(), args: e.args.into(), summary: e.summary.into(), example: e.example.into(), choices: (e.choices)() })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Do;

    fn place(scope: Scope) -> Place {
        if scope == Scope::Local { Place::Local } else { Place::Network }
    }

    #[test]
    fn every_command_has_exactly_one_entry() {
        for kind in Kind::ALL {
            assert_eq!(TABLE.iter().filter(|e| e.kind == *kind).count(), 1, "{kind:?}");
        }
        assert_eq!(TABLE.len(), Kind::ALL.len());
        let mut names: Vec<_> = TABLE.iter().map(|e| e.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), TABLE.len(), "a name is used twice");
    }

    #[test]
    fn each_entry_parses_its_own_example() {
        for e in TABLE {
            let command = parse(e.example, place(e.scope)).unwrap_or_else(|err| panic!("{}: {err}", e.example));
            assert_eq!(command.kind(), e.kind, "{}", e.example);
            assert!(e.example.starts_with(e.name) && !e.summary.is_empty());
            assert_eq!(e.example.contains(' '), !e.args.is_empty(), "{}: the example and the syntax disagree", e.example);
        }
    }

    #[test]
    fn places_keep_their_commands() {
        let names = |p| help(p).into_iter().map(|e| e.name).collect::<Vec<_>>();
        assert!(names(Place::Network).contains(&"screenshot".to_string()) && !names(Place::Network).contains(&"quit".to_string()));
        assert!(names(Place::Local).contains(&"snap".to_string()) && !names(Place::Local).contains(&"state".to_string()));
        for line in ["quit", "snap a", "type-file x"] {
            assert!(parse(line, Place::Network).unwrap_err().contains("steps file"), "{line}");
        }
        assert!(parse("screenshot", Place::Local).unwrap_err().contains("network"));
    }

    #[test]
    fn power_is_only_for_steps() {
        assert!(parse("hold power 1500", Place::Local).is_ok());
        for line in ["key power", "press power", "release power", "hold power 5"] {
            assert!(parse(line, Place::Network).unwrap_err().contains("physical"), "{line}");
        }
        assert!(!help(Place::Network).iter().any(|e| e.choices.contains(&"power".to_string())));
    }

    #[test]
    fn arguments_are_checked() {
        for line in ["", "jump 3", "wait", "wait soon", "wait 1 2", "key nope", "hold home", "touch 1", "swipe 1 2 3", "page nowhere", "keyboard braille", "awake now", "type"] {
            assert!(parse(line, Place::Local).is_err(), "{line:?}");
        }
        let err = parse("hold home", Place::Local).unwrap_err();
        assert!(err.contains("usage: hold <key> <ms>"), "{err}");
    }

    #[test]
    fn lines_become_timelines() {
        let t = parse("hold home 900", Place::Local).unwrap().timeline();
        assert_eq!((t.len(), t[1].0), (2, Duration::from_millis(900)));
        assert_eq!(t[0].1, Key::Hard(HardKey::Home).pressed());
        assert_eq!(parse("key home", Place::Local).unwrap().timeline()[1].1, Key::Hard(HardKey::Home).released());
        let typed = parse("type a.1", Place::Local).unwrap().timeline();
        assert_eq!(typed.iter().map(|(_, d)| d.clone()).collect::<Vec<_>>(), [Do::KbTap("a".into()), Do::KbTap(".".into()), Do::KbTap("1".into())]);
        assert_eq!((typed[0].0, typed[1].0), (Duration::ZERO, super::super::TYPING));
        assert_eq!(parse("wait 500", Place::Local).unwrap().timeline(), [(Duration::from_millis(500), Do::Nop)]);
        let tap = parse("touch 10 20", Place::Network).unwrap().timeline();
        assert_eq!(tap.iter().map(|(t, _)| *t).sum::<Duration>(), super::super::TAP);
        assert!(parse("state", Place::Network).unwrap().timeline().is_empty());
    }

    #[test]
    fn a_flag_is_listed_or_set() {
        assert_eq!(parse("flag", Place::Network).unwrap(), Command::Flag(None));
        assert_eq!(parse("flag boot-shown off", Place::Network).unwrap(), Command::Flag(Some((Flag::BootShown, false))));
        assert_eq!(parse("flag onboarding-seen on", Place::Network).unwrap(), Command::Flag(Some((Flag::OnboardingSeen, true))));
        for line in ["flag boot-shown", "flag nope off", "flag boot-shown maybe", "flag boot-shown off now"] {
            assert!(parse(line, Place::Network).is_err(), "{line:?}");
        }
        assert!(parse("flag", Place::Local).unwrap_err().contains("network"));
    }
}
