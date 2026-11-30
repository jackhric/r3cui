//! The input list as the remote shows it: the Inputs device's own list and the inputs made by hand, with the user's
//! names, hiding, order and slots.

use crate::host::config::Modules;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Input {
    pub id: String,
    pub name: String,
    pub hidden: bool,
    pub remote: Option<String>,
    pub ui: Option<String>,
    /// Renamed, hidden or placed by the user: not as the source reports it. Never set for an input made by hand,
    /// which has no report to differ from.
    pub changed: bool,
    /// Made by hand rather than listed by the Inputs device.
    pub custom: bool,
    /// The ids of the mark and the colour the user gave it.
    pub icon: Option<String>,
    pub colour: Option<String>,
}

/// Every input, hidden ones included: the ones the user placed first, in their order, then the rest as the source
/// lists them, then the hand-made ones not placed. `reported` is empty when there is no source, or it has listed
/// nothing yet. A hand-made input takes the place of a reported one with its id.
pub fn inputs(reported: &[String], m: &Modules) -> Vec<Input> {
    let custom = |id: &str| m.input(id).is_some_and(|e| e.custom);
    let placed = m.inputs.iter().filter(|e| e.placed && (e.custom || reported.contains(&e.id))).map(|e| e.id.as_str());
    let rest = reported.iter().map(String::as_str).filter(|id| !custom(id) && m.input(id).is_none_or(|e| !e.placed));
    let unplaced = m.inputs.iter().filter(|e| e.custom && !e.placed).map(|e| e.id.as_str());
    placed.chain(rest).chain(unplaced).map(|id| input(id, m)).collect()
}

fn input(id: &str, m: &Modules) -> Input {
    let entry = m.input(id);
    let custom = entry.is_some_and(|e| e.custom);
    Input {
        id: id.to_string(),
        name: entry.and_then(|e| e.name.clone()).unwrap_or_else(|| id.to_string()),
        hidden: entry.is_some_and(|e| e.hidden),
        remote: entry.and_then(|e| e.remote.clone()),
        ui: entry.and_then(|e| e.ui.clone()),
        changed: !custom && entry.is_some_and(|e| e.name.is_some() || e.hidden || e.placed),
        custom,
        icon: entry.and_then(|e| e.icon.clone()),
        colour: entry.and_then(|e| e.colour.clone()),
    }
}

/// The input with id `id`, the one that is on.
pub fn current<'a>(all: &'a [Input], id: &str) -> Option<&'a Input> {
    all.iter().find(|i| i.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reported() -> Vec<String> {
        ["ANDROID TV", "KODI", "NET", "PLAYSTATION 5"].map(String::from).to_vec()
    }

    fn ids(list: &[Input]) -> Vec<&str> {
        list.iter().map(|i| i.id.as_str()).collect()
    }

    #[test]
    fn the_sources_order_with_the_users_changes() {
        let mut m = Modules::default();
        assert_eq!(ids(&inputs(&reported(), &m)), ["ANDROID TV", "KODI", "NET", "PLAYSTATION 5"]);
        m.move_input(&reported(), "KODI", -1);
        m.rename("PLAYSTATION 5", "PS5");
        m.set_hidden("NET", true);
        let list = inputs(&reported(), &m);
        assert_eq!(ids(&list), ["KODI", "ANDROID TV", "NET", "PLAYSTATION 5"]);
        assert!(list[0].changed && list[1].changed, "both were placed");
        assert!(list[2].hidden && list[2].changed);
        assert_eq!((list[3].name.as_str(), list[3].changed), ("PS5", true));
    }

    #[test]
    fn inputs_the_source_dropped_are_left_out_but_kept() {
        let mut m = Modules::default();
        m.set_slot("XBOX 360", crate::host::config::Slot::Ui, Some(crate::host::testing::FAKE_PLAYER.id.into()));
        m.move_input(&["XBOX 360".into(), "KODI".into()], "KODI", -1);
        let list = inputs(&reported(), &m);
        assert_eq!(ids(&list), ["KODI", "ANDROID TV", "NET", "PLAYSTATION 5"]);
        assert!(m.input("XBOX 360").is_some());
    }

    #[test]
    fn no_source_and_nothing_made_means_no_inputs() {
        assert!(inputs(&[], &Modules::default()).is_empty());
        let mut m = Modules::default();
        m.set_slot("Default", crate::host::config::Slot::Ui, Some(crate::host::testing::FAKE_PLAYER.id.into()));
        assert!(!inputs(&[], &m).iter().any(|i| i.custom), "a slot on a name nobody lists makes no input");
    }

    #[test]
    fn hand_made_inputs_sit_beside_the_sources_and_move_like_them() {
        let mut m = Modules::default();
        let own = m.add_input("Shield", None, Some(crate::host::testing::FAKE_PLAYER.id.into())).unwrap();
        let list = inputs(&reported(), &m);
        assert_eq!(ids(&list), ["ANDROID TV", "KODI", "NET", "PLAYSTATION 5", own.as_str()]);
        let shield = list.last().unwrap();
        assert_eq!((shield.name.as_str(), shield.custom, shield.changed), ("Shield", true, false));
        assert_eq!(shield.ui.as_deref(), Some(crate::host::testing::FAKE_PLAYER.id));
        let order: Vec<String> = ids(&list).into_iter().map(String::from).collect();
        m.move_input(&order, &own, -4);
        let list = inputs(&reported(), &m);
        assert_eq!(list[0].id, own, "placed first, and the rest follow in the source's order");
        assert_eq!(ids(&inputs(&[], &m)), [own.as_str()], "without a source it is the whole list");
    }

    #[test]
    fn a_hand_made_input_wins_over_a_reported_one_with_its_id() {
        let mut m = Modules::default();
        m.inputs.push(crate::host::config::InputEntry { id: "KODI".into(), custom: true, ..Default::default() });
        let list = inputs(&reported(), &m);
        assert_eq!(list.iter().filter(|i| i.id == "KODI").count(), 1);
        assert!(list.iter().find(|i| i.id == "KODI").unwrap().custom);
    }
}
