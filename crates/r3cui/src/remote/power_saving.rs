//! The remote's power-saving settings on the Display page: the presets each is picked from, and the settings a pick
//! sends. The core owns them; r3cui shows what the core last said and changes one only through it.

use crate::coreapi::PowerSavingCfg;
use crate::i18n;
use crate::view::format::duration_label;
use crate::view::ui;
use crate::{AppWindow, Choice, PowerChoices, PowerSaving, PowerSetting};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::Cell;

/// Seconds. The core allows 0 to 60; Unfolded Circle's own UI starts at 10.
const SCREEN_OFF: [u32; 6] = [10, 15, 20, 30, 45, 60];
/// `standby_sec` 0: the remote never sleeps.
const NEVER: u32 = 0;
/// Seconds. Unfolded Circle's own UI stops at 5 min; the core allows up to 3 h.
const SLEEP: [u32; 8] = [30, 60, 120, 300, 600, 1800, 3600, NEVER];
/// The core's sensitivity levels, 0 (off) to 3.
const WAKE: [u32; 4] = [0, 1, 2, 3];

fn presets(setting: PowerSetting) -> &'static [u32] {
    match setting {
        PowerSetting::ScreenOff => &SCREEN_OFF,
        PowerSetting::Sleep => &SLEEP,
        PowerSetting::Wake => &WAKE,
    }
}

fn get(cfg: PowerSavingCfg, setting: PowerSetting) -> u32 {
    match setting {
        PowerSetting::ScreenOff => cfg.display_off_sec,
        PowerSetting::Sleep => cfg.standby_sec,
        PowerSetting::Wake => cfg.wakeup_sensitivity.into(),
    }
}

fn with(cfg: PowerSavingCfg, setting: PowerSetting, value: u32) -> PowerSavingCfg {
    match setting {
        PowerSetting::ScreenOff => PowerSavingCfg { display_off_sec: value, ..cfg },
        PowerSetting::Sleep => PowerSavingCfg { standby_sec: value, ..cfg },
        PowerSetting::Wake => PowerSavingCfg { wakeup_sensitivity: value.min(3) as u8, ..cfg },
    }
}

/// The presets in order, with the current value among them when the core has one of its own.
fn values(cfg: PowerSavingCfg, setting: PowerSetting) -> Vec<u32> {
    let mut values = presets(setting).to_vec();
    let current = get(cfg, setting);
    if !values.contains(&current) {
        values.push(current);
        values.sort_by_key(|&v| if setting == PowerSetting::Sleep && v == NEVER { u32::MAX } else { v });
    }
    values
}

fn label(setting: PowerSetting, value: u32) -> String {
    match (setting, value) {
        (PowerSetting::Sleep, NEVER) => i18n::tr("Never").to_string(),
        (PowerSetting::Wake, 0) => i18n::tr("Off").to_string(),
        (PowerSetting::Wake, 1) => i18n::tr("Low").to_string(),
        (PowerSetting::Wake, 2) => i18n::tr("Medium").to_string(),
        (PowerSetting::Wake, _) => i18n::tr("High").to_string(),
        (_, secs) if secs >= 3600 && secs % 3600 == 0 => i18n::trf("{} h", &[&(secs / 3600)]),
        (_, secs) => duration_label(secs.into()),
    }
}

/// The settings to send for the `index`th row of `setting`'s list, or None when that is what they are already.
pub(crate) fn picked(cfg: PowerSavingCfg, setting: PowerSetting, index: usize) -> Option<PowerSavingCfg> {
    let next = with(cfg, setting, *values(cfg, setting).get(index)?);
    (next != cfg).then_some(next)
}

fn choices(cfg: Option<PowerSavingCfg>, setting: PowerSetting) -> PowerChoices {
    let Some(cfg) = cfg else { return PowerChoices::default() };
    let current = get(cfg, setting);
    let values = values(cfg, setting);
    let rows: Vec<Choice> =
        values.iter().map(|&v| Choice { label: label(setting, v).into(), checked: v == current, ..Default::default() }).collect();
    PowerChoices {
        rows: ModelRc::new(VecModel::from(rows)),
        current: values.iter().position(|&v| v == current).unwrap_or(0) as i32,
        value: label(setting, current).into(),
    }
}

/// Puts `cfg` on the Display page and its pickers. None leaves them blank: the core has not said.
pub(crate) fn apply(app: &AppWindow, cfg: Option<PowerSavingCfg>) {
    let saving = app.global::<PowerSaving>();
    saving.set_screen_off(choices(cfg, PowerSetting::ScreenOff));
    saving.set_sleep(choices(cfg, PowerSetting::Sleep));
    saving.set_wake(choices(cfg, PowerSetting::Wake));
}

thread_local! {
    /// What the lists were last drawn from, and in which language, so they are drawn once a change.
    static DRAWN: Cell<Option<(Option<PowerSavingCfg>, usize)>> = const { Cell::new(None) };
}

pub(crate) fn show(weak: &slint::Weak<AppWindow>, cfg: Option<PowerSavingCfg>) {
    let key = (cfg, i18n::current());
    ui(weak, move |app| {
        if DRAWN.get() != Some(key) {
            DRAWN.set(Some(key));
            apply(&app, cfg);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const CFG: PowerSavingCfg = PowerSavingCfg { wakeup_sensitivity: 2, display_off_sec: 30, standby_sec: 300 };

    #[test]
    fn a_pick_changes_only_its_own_setting() {
        let i = SLEEP.iter().position(|&v| v == NEVER).unwrap();
        assert_eq!(picked(CFG, PowerSetting::Sleep, i), Some(PowerSavingCfg { standby_sec: NEVER, ..CFG }));
        assert_eq!(picked(CFG, PowerSetting::Wake, 0), Some(PowerSavingCfg { wakeup_sensitivity: 0, ..CFG }));
    }

    #[test]
    fn picking_the_current_value_sends_nothing() {
        let i = SCREEN_OFF.iter().position(|&v| v == 30).unwrap();
        assert_eq!(picked(CFG, PowerSetting::ScreenOff, i), None);
        assert_eq!(picked(CFG, PowerSetting::ScreenOff, 99), None);
    }

    #[test]
    fn a_value_of_the_cores_own_is_listed_in_order() {
        let cfg = PowerSavingCfg { display_off_sec: 25, standby_sec: 7200, ..CFG };
        assert_eq!(values(cfg, PowerSetting::ScreenOff), [10, 15, 20, 25, 30, 45, 60]);
        assert_eq!(values(cfg, PowerSetting::Sleep).last(), Some(&NEVER));
        assert_eq!(values(cfg, PowerSetting::Sleep)[7], 7200);
    }

    #[test]
    fn labels() {
        assert_eq!(label(PowerSetting::Sleep, NEVER), "Never");
        assert_eq!(label(PowerSetting::Sleep, 3600), "1 h");
        assert_eq!(label(PowerSetting::Sleep, 120), "2 min");
        assert_eq!(label(PowerSetting::ScreenOff, 45), "45 s");
        assert_eq!(label(PowerSetting::Wake, 2), "Medium");
    }
}
