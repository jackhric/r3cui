//! Steps: drive the live app through its own window, as a person with the remote would. `--steps <file> --out <dir>`
//! plays them and takes pictures along the way; `--record <video> --script steps:<file>` films them. One per line:
//!
//! ```text
//! wait 800          # milliseconds
//! key down          # up down left right ok back home menu input power, or a desktop key's character
//! hold home 900     # held for that long (home and power act on a hold)
//! press home        # a key held down until `release home`, to take a picture meanwhile
//! type 127.0.0.1    # tapped out on the on-screen keyboard, a key at a time
//! tap Done          # one keyboard key, by its label
//! type-file code.txt  # the file's text, read when this step comes: a code that exists only once the app is running
//! page menu        # open a page by name (home inputs menu display power wifi wifi-details wifi-connect wifi-network wifi-forget keyboard join-failed tracks
//!                   # feedback-lab integrations system r3-update r3-installing uninstall fw-update fw-installing
//!                   # web-config configurator), as a tap on its button would
//! keyboard url      # open the keyboard for a kind of text (password url email text), with made-up setup around it
//! snap inputs       # <out>/inputs.png (not when filming)
//! onboarding        # open the first-run tour at its welcome (keys then walk it)
//! awake             # put away the charger card the simulator always shows
//! quit
//! ```

use crate::Sys;
use crate::Kb;
use crate::view::screen::{Screen, page_by_name};
use crate::{AppWindow, InputKind, KbPurpose, PageId, Wifi};
use crate::input::keys;
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, Model as _, SharedString};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A key's press and release.
const PRESS: Duration = Duration::from_millis(60);
/// Between two keys tapped out by `type`, about a quick finger's pace.
const TYPING: Duration = Duration::from_millis(260);

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Do {
    Press(SharedString),
    Release(SharedString),
    /// One keyboard key, by its label; the keyboard's mode is switched first if it isn't showing.
    Tap(String),
    /// Every character of a file, as `type` would, read when the step comes.
    TypeFile(PathBuf),
    Page(PageId),
    Keyboard(InputKind),
    /// The first-run tour, from its welcome.
    Onboarding,
    Snap(String),
    Awake,
    Quit,
}

fn key_text(name: &str) -> SharedString {
    let k = match name {
        "up" => Key::UpArrow,
        "down" => Key::DownArrow,
        "left" => Key::LeftArrow,
        "right" => Key::RightArrow,
        "ok" => Key::Return,
        "back" => Key::Escape,
        "home" => return keys::HOME.into(),
        "menu" => return keys::MENU.into(),
        "input" => return keys::INPUT.into(),
        "power" => return keys::POWER.into(),
        other => return other.into(),
    };
    char::from(k).into()
}

/// The script as a timeline: each action with the time to wait before it.
pub(crate) fn parse(text: &str) -> Result<Vec<(Duration, Do)>, String> {
    let mut out = Vec::new();
    let mut wait = Duration::ZERO;
    let mut push = |wait: &mut Duration, d: Do| out.push((std::mem::take(wait), d));
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        let (verb, rest) = line.split_once(' ').map_or((line, ""), |(v, r)| (v, r.trim()));
        let err = |what: &str| format!("line {}: {verb} needs {what}", n + 1);
        let ms = |a: Option<&str>| a.and_then(|a| a.parse().ok()).map(Duration::from_millis);
        match verb {
            "" => {}
            "wait" => wait += ms(Some(rest)).ok_or(err("milliseconds"))?,
            "key" | "hold" => {
                let mut words = rest.split_whitespace();
                let text = key_text(words.next().ok_or(err("a key"))?);
                let held = if verb == "hold" { ms(words.next()).ok_or(err("milliseconds"))? } else { PRESS };
                push(&mut wait, Do::Press(text.clone()));
                wait = held;
                push(&mut wait, Do::Release(text));
                wait = Duration::from_millis(20);
            }
            "press" | "release" => {
                let text = key_text(rest.split_whitespace().next().ok_or(err("a key"))?);
                push(&mut wait, if verb == "press" { Do::Press(text) } else { Do::Release(text) });
            }
            "type" => {
                for c in rest.chars() {
                    push(&mut wait, Do::Tap(c.to_string()));
                    wait = TYPING;
                }
            }
            "tap" => push(&mut wait, Do::Tap(rest.to_string())),
            "type-file" if !rest.is_empty() => push(&mut wait, Do::TypeFile(rest.into())),
            "type-file" => return Err(err("a path")),
            "page" => push(&mut wait, Do::Page(page_by_name(rest).ok_or(err("a page name"))?)),
            "keyboard" => push(&mut wait, Do::Keyboard(input_kind(rest).ok_or(err("password, url, email or text"))?)),
            "snap" if !rest.is_empty() => push(&mut wait, Do::Snap(rest.to_string())),
            "snap" => return Err(err("a name")),
            "onboarding" => push(&mut wait, Do::Onboarding),
            "awake" => push(&mut wait, Do::Awake),
            "quit" => push(&mut wait, Do::Quit),
            other => return Err(format!("line {}: no step {other:?}", n + 1)),
        }
    }
    Ok(out)
}

fn input_kind(name: &str) -> Option<InputKind> {
    Some(match name {
        "password" => InputKind::Password,
        "url" => InputKind::Url,
        "email" => InputKind::Email,
        "text" => InputKind::Text,
        _ => return None,
    })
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

pub(crate) fn load(script: &Path) -> anyhow::Result<Vec<(Duration, Do)>> {
    parse(&std::fs::read_to_string(script)?).map_err(anyhow::Error::msg)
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

/// Does one action; `false` when it was the last.
pub(crate) fn perform(app: &AppWindow, action: &Do, out: Option<&Path>) -> bool {
    match action {
        Do::Press(text) => app.window().dispatch_event(WindowEvent::KeyPressed { text: text.clone() }),
        Do::Release(text) => app.window().dispatch_event(WindowEvent::KeyReleased { text: text.clone() }),
        Do::TypeFile(path) => match std::fs::read_to_string(path) {
            Ok(text) => text.trim().chars().for_each(|c| {
                perform(app, &Do::Tap(c.to_string()), out);
            }),
            Err(e) => tracing::warn!("steps: {}: {e}", path.display()),
        },
        Do::Tap(label) => {
            // Digits and symbols live on the other layout; capitals need shift, which a script doesn't ask for.
            let found = key_with(app, label).or_else(|| {
                press_key(app, key_with(app, "123").or_else(|| key_with(app, "abc"))?);
                key_with(app, label)
            });
            match found {
                Some(key) => press_key(app, key),
                None => tracing::warn!("steps: no key {label:?} on the keyboard"),
            }
        }
        Do::Page(page) => app.go_to(*page, 0),
        Do::Keyboard(kind) => open_keyboard(app, *kind),
        Do::Onboarding => app.global::<crate::Onboard>().invoke_begin(),
        Do::Snap(name) => {
            if let Some(dir) = out {
                snap(app, &dir.join(format!("{name}.png")));
            }
        }
        Do::Awake => {
            app.global::<Sys>().set_charge_card(false);
            app.global::<Sys>().set_resting(false);
        }
        Do::Quit => return false,
    }
    true
}

fn snap(app: &AppWindow, path: &Path) {
    let saved = app.window().take_snapshot().map_err(anyhow::Error::from).and_then(|buf| {
        image::save_buffer(path, buf.as_bytes(), buf.width(), buf.height(), image::ColorType::Rgba8)?;
        Ok(())
    });
    println!("{} {saved:?}", path.display());
}

/// `--steps`: plays the script, taking its pictures into `out`, then quits.
pub fn run(app: &AppWindow, script: &Path, out: PathBuf) -> anyhow::Result<slint::Timer> {
    let mut timeline = load(script)?.into_iter();
    std::fs::create_dir_all(&out)?;
    let weak = app.as_weak();
    // Two seconds for the window to come up and the drivers to connect.
    let mut due = Instant::now() + Duration::from_secs(2);
    let mut next = timeline.next();
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(10), move || {
        let Some(app) = weak.upgrade() else { return };
        while let Some((wait, action)) = &next {
            if Instant::now() < due + *wait {
                return;
            }
            due += *wait;
            if !perform(&app, action, Some(&out)) {
                break;
            }
            next = timeline.next();
        }
        let _ = slint::quit_event_loop();
    });
    Ok(timer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_become_a_timeline() {
        let t = parse("awake\nwait 500 # settle\nkey down\nhold home 900\ntype a.1\nsnap x\n\nquit").unwrap();
        let down = key_text("down");
        assert_eq!(t[0], (Duration::ZERO, Do::Awake));
        assert_eq!(t[1], (Duration::from_millis(500), Do::Press(down.clone())));
        assert_eq!(t[2], (PRESS, Do::Release(down)));
        assert_eq!(t[3], (Duration::from_millis(20), Do::Press("h".into())));
        assert_eq!(t[4], (Duration::from_millis(900), Do::Release("h".into())));
        assert_eq!(t[5..8].iter().map(|(_, d)| d.clone()).collect::<Vec<_>>(), [Do::Tap("a".into()), Do::Tap(".".into()), Do::Tap("1".into())]);
        assert_eq!(t[6].0, TYPING);
        assert_eq!(t.last(), Some(&(Duration::ZERO, Do::Quit)));
        assert_eq!(parse("press home\nrelease home").unwrap()[1], (Duration::ZERO, Do::Release("h".into())));
        assert!(parse("jump 3").unwrap_err().contains("line 1"));
        assert!(parse("wait soon").is_err());
    }
}
