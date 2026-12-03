//! `modules.json`: the drivers set up, what global control points at, and the user's changes to the input list.
//! Every edit the Integrations pages make is a method here, so the rules (removing a driver clears its slots, an
//! input moved keeps the rest in order) are tested without a screen.

use crate::input::Button;
use r3cui_sdk::api::Field;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Modules {
    /// Instance id → its driver type and settings.
    pub drivers: BTreeMap<String, DriverEntry>,
    pub global: Global,
    /// The user's order; sources not listed follow in the order the source reports them.
    pub inputs: Vec<InputEntry>,
    /// The hand-made input r3cui is on. Unset, r3cui is on the Inputs device's current input.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
}

/// What an input made by hand is called in `modules.json` before its own name: `custom-1`, `custom-2`, ...
const CUSTOM_ID: &str = "custom-";
/// The one input older versions made up when there was no Inputs device.
const LEGACY_DEFAULT: &str = "Default";

pub use r3cui_sdk::DriverEntry;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Global {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume: Option<Binding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<Binding>,
    /// Unset, power follows the source: `Modules::power_binding`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub power: Option<Binding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice: Option<Binding>,
    /// What holding a key runs. Only keys with `Button::takes_action`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub holds: BTreeMap<Button, HoldAction>,
}

/// A script, button or scene a held key runs; its kind is the target's domain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldAction {
    #[serde(flatten)]
    pub binding: Binding,
    pub name: String,
    /// The id of one of `marks`, as an input's `icon` is.
    pub mark: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binding {
    pub driver: String,
    pub target: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct InputEntry {
    /// The source's name as it reports it (Home Assistant gives inputs no other id), or what `Modules::add_input` made
    /// for one made by hand.
    pub id: String,
    /// Made by hand: no Inputs device lists it, so it can be deleted, and picking it sends nothing to the device.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub custom: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ui: Option<String>,
    /// Placed by the user rather than left in the source's order.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub placed: bool,
    /// The mark the user gave it, by its id; the app knows the marks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// The colour the user gave it, by its id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colour: Option<String>,
}

impl InputEntry {
    fn is_empty(&self) -> bool {
        !self.custom && self.name.is_none() && !self.hidden && self.remote.is_none() && self.ui.is_none() && !self.placed && self.icon.is_none() && self.colour.is_none()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Remote,
    Ui,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Volume,
    Source,
    Power,
    Voice,
}

impl Modules {
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut m: Self = serde_json::from_str(text).map_err(|e| e.to_string())?;
        m.migrate();
        Ok(m)
    }

    /// The implicit Default input older versions kept: with slots it is an ordinary hand-made input (its name, hidden
    /// and place carry over), without any it is dropped.
    fn migrate(&mut self) {
        self.inputs.retain_mut(|e| {
            if e.custom || e.id != LEGACY_DEFAULT {
                return true;
            }
            e.custom = e.remote.is_some() || e.ui.is_some();
            e.custom
        });
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("modules serialise") + "\n"
    }

    /// What power is bound to: its own binding, else wherever the source is, so a `modules.json` from before power
    /// had its own keeps working.
    pub fn power_binding(&self) -> Option<&Binding> {
        self.global.power.as_ref().or(self.global.source.as_ref())
    }

    /// What `role` is bound to, power as `power_binding` has it.
    pub fn binding(&self, role: Role) -> Option<&Binding> {
        match role {
            Role::Volume => self.global.volume.as_ref(),
            Role::Source => self.global.source.as_ref(),
            Role::Power => self.power_binding(),
            Role::Voice => self.global.voice.as_ref(),
        }
    }

    pub fn input(&self, id: &str) -> Option<&InputEntry> {
        self.inputs.iter().find(|i| i.id == id)
    }

    fn input_mut(&mut self, id: &str) -> &mut InputEntry {
        match self.inputs.iter().position(|i| i.id == id) {
            Some(at) => &mut self.inputs[at],
            None => {
                self.inputs.push(InputEntry { id: id.to_string(), ..Default::default() });
                self.inputs.last_mut().unwrap()
            }
        }
    }

    fn tidy(&mut self) {
        self.inputs.retain(|i| !i.is_empty());
    }

    /// Adds a driver of `kind` with its defaults; the instance id is the type's, one per type for now.
    pub fn add_driver(&mut self, kind: &str, defaults: Map<String, Value>) -> String {
        self.drivers.entry(kind.to_string()).or_insert(DriverEntry { kind: kind.to_string(), fields: defaults });
        kind.to_string()
    }

    /// Removes a driver and everything that pointed at it.
    pub fn remove_driver(&mut self, id: &str) {
        self.drivers.remove(id);
        for role in [&mut self.global.volume, &mut self.global.source, &mut self.global.power, &mut self.global.voice] {
            if role.as_ref().is_some_and(|b| b.driver == id) {
                *role = None;
            }
        }
        self.global.holds.retain(|_, h| h.binding.driver != id);
        for input in &mut self.inputs {
            for slot in [&mut input.remote, &mut input.ui] {
                if slot.as_deref() == Some(id) {
                    *slot = None;
                }
            }
        }
        self.tidy();
    }

    /// An empty value clears the field.
    pub fn set_field(&mut self, driver: &str, field: &Field, value: &str) {
        if let Some(d) = self.drivers.get_mut(driver) {
            d.set(field, value);
        }
    }

    pub fn set_flag(&mut self, driver: &str, field: &Field, on: bool) {
        if let Some(d) = self.drivers.get_mut(driver) {
            d.set_flag(field, on);
        }
    }

    pub fn bind(&mut self, role: Role, binding: Option<Binding>) {
        match role {
            Role::Volume => self.global.volume = binding,
            Role::Source => self.global.source = binding,
            Role::Power => self.global.power = binding,
            Role::Voice => self.global.voice = binding,
        }
    }

    /// Gives `button` a held action, replacing any it had. A key that is not `takes_action` is refused.
    #[allow(dead_code)] // the Key actions page comes next
    pub fn set_hold(&mut self, button: Button, action: HoldAction) -> bool {
        if !button.takes_action() {
            return false;
        }
        self.global.holds.insert(button, action);
        true
    }

    #[allow(dead_code)] // the Key actions page comes next
    pub fn remove_hold(&mut self, button: Button) {
        self.global.holds.remove(&button);
    }

    /// Clears every global binding and every hold.
    #[allow(dead_code)] // the Key actions page comes next
    pub fn reset_global(&mut self) {
        self.global = Global::default();
    }

    pub fn set_slot(&mut self, input: &str, slot: Slot, driver: Option<String>) {
        let entry = self.input_mut(input);
        match slot {
            Slot::Remote => entry.remote = driver,
            Slot::Ui => entry.ui = driver,
        }
        self.tidy();
    }

    /// Makes an input by hand and returns its id. A blank name makes nothing.
    pub fn add_input(&mut self, name: &str, remote: Option<String>, ui: Option<String>) -> Option<String> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        let id = (1..).map(|n| format!("{CUSTOM_ID}{n}")).find(|id| self.input(id).is_none()).expect("ids run out last");
        self.inputs.push(InputEntry { id: id.clone(), custom: true, name: Some(name.to_string()), remote, ui, ..Default::default() });
        Some(id)
    }

    /// Deletes an input made by hand; one an Inputs device lists is only hidden. Whether it was deleted.
    pub fn remove_input(&mut self, id: &str) -> bool {
        let Some(at) = self.inputs.iter().position(|e| e.id == id && e.custom) else { return false };
        self.inputs.remove(at);
        if self.current.as_deref() == Some(id) {
            self.current = None;
        }
        true
    }

    /// An empty name, or the source's own, removes the rename. An input made by hand always has one: an empty name
    /// leaves it as it was.
    pub fn rename(&mut self, input: &str, name: &str) {
        let name = name.trim();
        if self.input(input).is_some_and(|e| e.custom) {
            if !name.is_empty() {
                self.input_mut(input).name = Some(name.to_string());
            }
            return;
        }
        self.input_mut(input).name = (!name.is_empty() && name != input).then(|| name.to_string());
        self.tidy();
    }

    pub fn set_icon(&mut self, input: &str, icon: Option<String>) {
        self.input_mut(input).icon = icon;
        self.tidy();
    }

    pub fn set_colour(&mut self, input: &str, colour: Option<String>) {
        self.input_mut(input).colour = colour;
        self.tidy();
    }

    pub fn set_hidden(&mut self, input: &str, hidden: bool) {
        self.input_mut(input).hidden = hidden;
        self.tidy();
    }

    /// Moves an input one place among `order` (the list as shown, hidden ones included). Every input from the top
    /// down to the ones swapped is pinned in place, so the move holds however the source reorders its list later.
    pub fn move_input(&mut self, order: &[String], input: &str, by: isize) {
        let Some(from) = order.iter().position(|i| i == input) else { return };
        let to = from as isize + by;
        if to < 0 || to as usize >= order.len() {
            return;
        }
        let mut order = order.to_vec();
        order.swap(from, to as usize);
        let pinned = from.max(to as usize);
        let mut entries = Vec::with_capacity(self.inputs.len().max(order.len()));
        for (i, id) in order.iter().enumerate() {
            let mut entry = self.input(id).cloned().unwrap_or_else(|| InputEntry { id: id.clone(), ..Default::default() });
            entry.placed |= i <= pinned;
            entries.push(entry);
        }
        entries.extend(self.inputs.iter().filter(|e| !order.contains(&e.id)).cloned());
        self.inputs = entries;
        self.tidy();
    }

    /// Back to how the source reports it: its own name, shown, in its own place. The slots stay. An input made by
    /// hand keeps its name, which is all it has.
    pub fn reset_input(&mut self, input: &str) {
        let entry = self.input_mut(input);
        if !entry.custom {
            entry.name = None;
        }
        (entry.hidden, entry.placed) = (false, false);
        self.tidy();
    }
}

pub(crate) const KNOWN_FILE: &str = "targets.json";
pub(crate) const MODULES_FILE: &str = "modules.json";

/// Where `modules.json` lives: read and written in `dir`, with `seed` the copy shipped in the archive. Whichever was
/// written last wins: a new archive (with a token pasted into its copy) takes over, and changes made on the remote
/// since it was installed stay.
#[derive(Debug, Clone)]
pub struct Store {
    pub path: PathBuf,
    pub seed: Option<PathBuf>,
}

impl Store {
    pub fn new(dir: &Path, seed_dir: Option<&Path>) -> Self {
        Self { path: dir.join(MODULES_FILE), seed: seed_dir.map(|d| d.join(MODULES_FILE)).filter(|s| *s != dir.join(MODULES_FILE)) }
    }

    /// Where the drivers' last target lists are kept (`KnownTargets`), beside the modules.
    pub fn known_path(&self) -> PathBuf {
        self.path.with_file_name(KNOWN_FILE)
    }

    /// The saved modules; `None` when there are none anywhere yet. A file that doesn't parse is an error, so a
    /// typo is never silently replaced by an empty setup.
    pub fn load(&self) -> Result<Option<Modules>, String> {
        let written = |p: &PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        // On a tie the remote's own copy wins: it comes last, and `max_by_key` keeps the last of equals.
        let newest = self.seed.iter().chain(std::iter::once(&self.path)).filter_map(|p| Some((written(p)?, p))).max_by_key(|(t, _)| *t);
        let Some((_, path)) = newest else { return Ok(None) };
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Modules::parse(&text).map(Some).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Written beside and renamed over, so a power loss leaves the old file or the new one, never half of one.
    pub fn save(&self, modules: &Modules) -> Result<(), String> {
        let tmp = self.path.with_extension("json.tmp");
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(&tmp, modules.to_json()).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &self.path).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Modules {
        Modules::parse(
            r#"{
              "drivers": {
                "homeassistant": { "type": "homeassistant", "url": "http://ha:8123", "token": "t" },
                "kodi": { "type": "kodi", "host": "kodi", "ws_port": 9090 }
              },
              "global": {
                "volume": { "driver": "homeassistant", "target": "media_player.receiver" },
                "source": { "driver": "homeassistant", "target": "media_player.receiver" }
              },
              "inputs": [ { "id": "KODI", "remote": "kodi", "ui": "kodi" }, { "id": "NET", "hidden": true } ]
            }"#,
        )
        .unwrap()
    }

    #[test]
    fn round_trips() {
        let m = sample();
        assert_eq!(Modules::parse(&m.to_json()).unwrap(), m);
        assert_eq!(m.drivers["kodi"].text("ws_port").as_deref(), Some("9090"));
        assert_eq!(m.drivers["kodi"].text("missing"), None);
        assert!(!m.to_json().contains("placed"), "defaults stay out of the file");
    }

    #[test]
    fn power_follows_the_source_until_bound_on_its_own() {
        let mut m = sample();
        assert_eq!(m.global.power, None, "a file from before power had its own");
        assert_eq!(m.power_binding(), m.global.source.as_ref());
        assert!(!m.to_json().contains("power"), "unset stays out of the file");
        let own = Binding { driver: "homeassistant".into(), target: "media_player.tv".into() };
        m.bind(Role::Power, Some(own.clone()));
        assert_eq!(m.power_binding(), Some(&own));
        assert_eq!(Modules::parse(&m.to_json()).unwrap(), m);
        m.bind(Role::Power, None);
        assert_eq!(m.power_binding(), m.global.source.as_ref());
        m.bind(Role::Source, None);
        assert_eq!(m.power_binding(), None);
    }

    #[test]
    fn removing_a_driver_clears_what_pointed_at_it() {
        let mut m = sample();
        m.remove_driver("kodi");
        assert_eq!(m.input("KODI"), None, "nothing left on it");
        assert!(m.global.volume.is_some());
        m.bind(Role::Power, m.global.volume.clone());
        m.remove_driver("homeassistant");
        assert_eq!(m.global, Global::default());
        assert!(m.input("NET").unwrap().hidden);
    }

    fn movie_night() -> HoldAction {
        HoldAction { binding: Binding { driver: "homeassistant".into(), target: "script.movie_night".into() }, name: "Movie night".into(), mark: "tv".into() }
    }

    #[test]
    fn a_file_without_holds_is_written_back_unchanged() {
        let text = sample().to_json();
        assert!(!text.contains("holds"));
        assert_eq!(Modules::parse(&text).unwrap().to_json(), text);
    }

    #[test]
    fn a_hold_is_kept_as_its_target_name_and_mark() {
        let mut m = sample();
        assert!(m.set_hold(Button::Play, movie_night()));
        let json: Value = serde_json::from_str(&m.to_json()).unwrap();
        assert_eq!(json["global"]["holds"], serde_json::json!({ "play": { "driver": "homeassistant", "target": "script.movie_night", "name": "Movie night", "mark": "tv" } }));
        assert_eq!(Modules::parse(&m.to_json()).unwrap(), m);
        m.set_hold(Button::DpadMiddle, movie_night());
        assert!(m.to_json().contains("\"ok\""));
    }

    #[test]
    fn holds_are_replaced_removed_and_refused_on_locked_keys() {
        let mut m = sample();
        assert!(!m.set_hold(Button::Home, movie_night()), "Home is the remote's own");
        assert!(m.global.holds.is_empty());
        m.set_hold(Button::Play, movie_night());
        let goodnight = HoldAction { name: "Goodnight".into(), ..movie_night() };
        m.set_hold(Button::Play, goodnight.clone());
        assert_eq!(m.global.holds, BTreeMap::from([(Button::Play, goodnight)]));
        m.remove_hold(Button::Play);
        m.remove_hold(Button::Play);
        assert!(m.global.holds.is_empty());
    }

    #[test]
    fn resetting_global_control_clears_the_roles_and_the_holds() {
        let mut m = sample();
        let binding = m.global.volume.clone();
        m.bind(Role::Power, binding.clone());
        m.bind(Role::Voice, binding);
        m.set_hold(Button::Stop, movie_night());
        m.reset_global();
        assert_eq!(m.global, Global::default());
        assert_eq!(m.drivers.len(), 2, "the drivers stay");
        assert!(m.input("KODI").is_some(), "so do the inputs");
    }

    #[test]
    fn removing_a_driver_drops_its_holds() {
        let mut m = sample();
        m.set_hold(Button::Play, movie_night());
        m.remove_driver("kodi");
        assert_eq!(m.global.holds.len(), 1);
        m.remove_driver("homeassistant");
        assert!(m.global.holds.is_empty());
    }

    #[test]
    fn fields_are_set_and_cleared() {
        let mut m = sample();
        let host = Field { key: "host", label: "Host", kind: r3cui_sdk::api::FieldKind::Text, required: true, default: None };
        m.set_field("kodi", &host, " theater.local ");
        assert_eq!(m.drivers["kodi"].fields["host"], Value::from("theater.local"));
        m.set_field("kodi", &host, "");
        assert!(!m.drivers["kodi"].fields.contains_key("host"));
    }

    #[test]
    fn renaming_to_the_sources_own_name_is_no_rename() {
        let mut m = sample();
        m.rename("PLAYSTATION 5", "PS5");
        assert_eq!(m.input("PLAYSTATION 5").unwrap().name.as_deref(), Some("PS5"));
        m.rename("PLAYSTATION 5", "PLAYSTATION 5");
        assert_eq!(m.input("PLAYSTATION 5"), None);
        m.set_hidden("NET", false);
        assert_eq!(m.input("NET"), None);
    }

    #[test]
    fn moving_pins_the_inputs_above() {
        let mut m = sample();
        let order: Vec<String> = ["A", "KODI", "NET", "B"].map(String::from).to_vec();
        m.move_input(&order, "NET", -1);
        let ids: Vec<&str> = m.inputs.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["A", "NET", "KODI"]);
        assert!(m.inputs.iter().all(|i| i.placed));
        assert_eq!(m.input("KODI").unwrap().ui.as_deref(), Some("kodi"), "slots move with it");
        m.move_input(&order, "A", -1);
        assert_eq!(m.inputs.len(), 3, "can't move past the top");
        m.reset_input("A");
        assert_eq!(m.input("A"), None);
    }

    #[test]
    fn inputs_made_by_hand_are_added_renamed_hidden_and_deleted() {
        let mut m = sample();
        assert_eq!(m.add_input("  ", None, None), None);
        let a = m.add_input("Shield", Some("kodi".into()), None).unwrap();
        let b = m.add_input("Shield", None, Some("kodi".into())).unwrap();
        assert_ne!(a, b, "the same name twice is two inputs");
        assert!(m.input(&a).unwrap().custom);
        m.rename(&a, "Nvidia Shield");
        m.rename(&a, "  ");
        assert_eq!(m.input(&a).unwrap().name.as_deref(), Some("Nvidia Shield"), "a blank name leaves it as it was");
        m.set_hidden(&a, true);
        m.reset_input(&a);
        assert_eq!((m.input(&a).unwrap().name.as_deref(), m.input(&a).unwrap().hidden), (Some("Nvidia Shield"), false));
        m.remove_driver("kodi");
        assert!(m.input(&a).is_some() && m.input(&a).unwrap().remote.is_none(), "removing a driver empties its slots, not the input");

        m.current = Some(a.clone());
        assert_eq!(Modules::parse(&m.to_json()).unwrap(), m, "the current input is kept in the file");
        assert!(!m.remove_input("NET"), "a device's input is never deleted");
        assert!(m.input("NET").is_some());
        assert!(m.remove_input(&a));
        assert_eq!((m.input(&a), m.current.clone()), (None, None), "and it is not the current one any more");
        assert!(!Modules::default().to_json().contains("current"));
    }

    #[test]
    fn the_old_default_input_becomes_an_input_made_by_hand_or_goes() {
        let m = Modules::parse(
            r#"{ "inputs": [
                 { "id": "Default", "name": "Living room", "hidden": true, "placed": true, "remote": "kodi", "ui": "kodi" },
                 { "id": "KODI", "ui": "kodi" } ] }"#,
        )
        .unwrap();
        let d = m.input("Default").unwrap();
        assert_eq!((d.custom, d.name.as_deref(), d.hidden, d.placed, d.remote.as_deref()), (true, Some("Living room"), true, true, Some("kodi")));
        assert!(!m.input("KODI").unwrap().custom, "only Default was ever made up");
        assert_eq!(Modules::parse(&m.to_json()).unwrap(), m, "settled once, then left alone");

        let empty = Modules::parse(r#"{ "inputs": [ { "id": "Default" }, { "id": "Default", "hidden": true } ] }"#).unwrap();
        assert!(empty.inputs.is_empty(), "with no slots there is nothing to keep");
        let m = Modules::parse(r#"{ "inputs": [ { "id": "Default", "ui": "kodi" } ] }"#).unwrap();
        assert_eq!(m.input("Default").map(|e| (e.custom, e.name.clone())), Some((true, None)), "shown under its old name");
    }

    #[test]
    fn the_store_seeds_then_saves() {
        let dir = std::env::temp_dir().join(format!("r3cui-store-{}", std::process::id()));
        let (data, seed) = (dir.join("data"), dir.join("config"));
        std::fs::create_dir_all(&seed).unwrap();
        let store = Store::new(&data, Some(&seed));
        assert_eq!(store.load().unwrap(), None);
        std::fs::write(seed.join("modules.json"), sample().to_json()).unwrap();
        assert_eq!(store.load().unwrap(), Some(sample()));
        let mut m = sample();
        m.remove_driver("kodi");
        std::thread::sleep(std::time::Duration::from_millis(20));
        store.save(&m).unwrap();
        assert_eq!(store.load().unwrap(), Some(m), "changes made here outlast the archive's copy");
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(seed.join("modules.json"), sample().to_json()).unwrap();
        assert_eq!(store.load().unwrap(), Some(sample()), "a newer archive's copy takes over");
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&store.path, "{ nope").unwrap();
        assert!(store.load().is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
