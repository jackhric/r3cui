//! Steps: a file of the command language (`crate::command`, `help` lists it) played through the live app's own window,
//! as a person with the remote would. `--steps <file> --out <dir>` plays it and takes pictures along the way;
//! `--record <video> --script steps:<file>` films it. One command per line, `#` starts a comment:
//!
//! ```text
//! wait 800          # milliseconds
//! key down          # a hard key, by r3ctl's names; steps also have `power`
//! hold home 900     # held for that long (home and power act on a hold)
//! type 127.0.0.1    # tapped out on the on-screen keyboard, a key at a time
//! kbtap Done        # one keyboard key, by its label
//! page menu         # open a page by name, as a tap on its button would
//! snap inputs       # <out>/inputs.png (not when filming)
//! quit
//! ```
//!
//! This file only plays: the timing between lines, the pictures, the end. Parsing is the command module's.

use crate::app::UiAction;
use crate::command::{self, Ctx, Flow, Place, Step};
use crate::AppWindow;
use slint::ComponentHandle;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

/// Two seconds for the window to come up and the drivers to connect.
const START: Duration = Duration::from_secs(2);
const TICK: Duration = Duration::from_millis(10);

/// The script as a timeline: each step with the time to wait before it.
fn parse(text: &str) -> Result<Vec<Step>, String> {
    let mut timeline = Vec::new();
    for (n, line) in r3ctl::script_lines(text) {
        timeline.extend(command::parse(line, Place::Local).map_err(|e| format!("line {n}: {e}"))?.timeline());
    }
    Ok(timeline)
}

pub(crate) fn load(script: &Path) -> anyhow::Result<Vec<Step>> {
    parse(&std::fs::read_to_string(script)?).map_err(anyhow::Error::msg)
}

/// `--steps`: plays the script, taking its pictures into `out`, then quits.
pub fn run(app: &AppWindow, script: &Path, out: PathBuf, actions: mpsc::UnboundedSender<UiAction>) -> anyhow::Result<slint::Timer> {
    let mut timeline = load(script)?.into_iter();
    std::fs::create_dir_all(&out)?;
    let weak = app.as_weak();
    let mut due = Instant::now() + START;
    let mut next = timeline.next();
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, TICK, move || {
        let Some(app) = weak.upgrade() else { return };
        while let Some((wait, act)) = &next {
            if Instant::now() < due + *wait {
                return;
            }
            due += *wait;
            if command::perform(&app, act, &Ctx { actions: &actions, out: Some(&out) }) == Flow::Stop {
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
    use command::Do;

    #[test]
    fn scripts_become_a_timeline() {
        let t = parse("awake\nwait 500 # settle\nkey down\n\nsnap x\nquit").unwrap();
        assert_eq!(t.first(), Some(&(Duration::ZERO, Do::Awake)));
        assert!(t.contains(&(Duration::from_millis(500), Do::Nop)));
        assert_eq!(t.last(), Some(&(Duration::ZERO, Do::Quit)));
        assert!(parse("awake\njump 3").unwrap_err().starts_with("line 2:"));
        assert!(parse("state").is_err());
    }

    #[test]
    fn every_script_in_the_repo_parses() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../scripts");
        let mut found = 0;
        for file in std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "steps")) {
            load(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
            found += 1;
        }
        assert!(found > 0);
    }
}
