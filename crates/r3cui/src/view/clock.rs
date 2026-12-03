//! Hardware → Time on screen: the Time page's rows, the zone picker and the Set time page's readout.

use crate::clock::{self, zones, State, Sync};
use crate::i18n;
use crate::view::ui;
use crate::{AppWindow, Choice, Clock, ZoneGroup};
use chrono::{DateTime, FixedOffset, Utc};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::RefCell;

thread_local! {
    /// What the page was last given, so a second's tick that changes nothing redraws nothing.
    static DRAWN: RefCell<Option<(Vec<Choice>, ZonesDrawn)>> = const { RefCell::new(None) };
}

/// The zone picker is drawn again only when the list or the remote's zone changes.
#[derive(PartialEq)]
struct ZonesDrawn {
    zone: Option<&'static str>,
    count: usize,
}

pub(crate) fn show(weak: &slint::Weak<AppWindow>) {
    ui(weak, |app| {
        let s = clock::state();
        let utc = Utc::now();
        let now = s.at(utc);
        let rows = rows(&s, &now);
        let zones_drawn = ZonesDrawn { zone: s.zone.map(|z| z.name()), count: s.regions.iter().map(|r| r.zones.len()).sum() };
        let g = app.global::<Clock>();
        g.set_time(clock::time(&now, s.h24).into());
        g.set_date(now.format_localized("%A %-d %B", locale()).to_string().into());
        g.set_hour(now.format(if s.h24 { "%H" } else { "%-I %p" }).to_string().into());
        g.set_minute(now.format("%M").to_string().into());
        g.set_auto(s.saved.auto);
        DRAWN.with_borrow_mut(|drawn| {
            let (rows_same, zones_same) = drawn.as_ref().map_or((false, false), |(r, z)| (*r == rows, *z == zones_drawn));
            if !rows_same {
                g.set_rows(ModelRc::new(VecModel::from(rows.clone())));
            }
            if !zones_same {
                show_zones(&g, &s, utc);
            }
            *drawn = Some((rows, zones_drawn));
        });
    });
}

fn rows(s: &State, now: &DateTime<FixedOffset>) -> Vec<Choice> {
    let on_off = |on: bool| if on { i18n::tr("On") } else { i18n::tr("Off") };
    let server = s.saved.server.as_str();
    let source = match (s.saved.auto, s.sync) {
        (false, _) => i18n::tr("Set by hand").to_string(),
        (true, Sync::Synced) => i18n::trf("From {}", &[&server]),
        (true, Sync::Asking) => i18n::trf("Asking {}…", &[&server]),
        (true, Sync::Failed) => i18n::trf("Could not reach {}", &[&server]),
    };
    let (city, offset) = match s.zone {
        Some(tz) => (zones::city(tz.name()), zones::offset_label(tz, now.to_utc())),
        None => (i18n::tr("Not set").to_string(), String::new()),
    };
    let mut rows = vec![
        Choice { label: i18n::tr("Time").into(), detail: source.into(), value: clock::time(now, s.h24).into(), chevron: !s.saved.auto, ..Default::default() },
        Choice { label: i18n::tr("24-hour clock").into(), value: on_off(s.h24).into(), ..Default::default() },
        Choice { label: i18n::tr("Time zone").into(), detail: offset.into(), value: city.into(), chevron: true, ..Default::default() },
        Choice { label: i18n::tr("Set automatically").into(), detail: i18n::tr("From a time server").into(), value: on_off(s.saved.auto).into(), ..Default::default() },
    ];
    if s.saved.auto {
        rows.push(Choice { label: i18n::tr("Time server").into(), value: server.into(), chevron: true, ..Default::default() });
    }
    rows
}

fn show_zones(g: &Clock, s: &State, utc: DateTime<Utc>) {
    let current = s.zone.and_then(|tz| zones::find(&s.regions, tz.name()));
    let regions: Vec<Choice> = s
        .regions
        .iter()
        .enumerate()
        .map(|(r, region)| {
            let here = current.filter(|(cr, _)| *cr == r).map(|(_, z)| zones::city(&region.zones[z].name)).unwrap_or_default();
            Choice { label: zones::region_label(region.key).into(), detail: here.into(), chevron: true, ..Default::default() }
        })
        .collect();
    let groups: Vec<ZoneGroup> = s
        .regions
        .iter()
        .enumerate()
        .map(|(r, region)| {
            let rows: Vec<Choice> = region
                .zones
                .iter()
                .enumerate()
                .map(|(z, zone)| Choice {
                    label: zones::city(&zone.name).into(),
                    detail: zones::area(&zone.name).into(),
                    value: zones::offset_label(zone.tz, utc).into(),
                    checked: current == Some((r, z)),
                    ..Default::default()
                })
                .collect();
            ZoneGroup { rows: ModelRc::new(VecModel::from(rows)), current: current.filter(|(cr, _)| *cr == r).map_or(-1, |(_, z)| z as i32) }
        })
        .collect();
    g.set_regions(ModelRc::new(VecModel::from(regions)));
    g.set_zones(ModelRc::new(VecModel::from(groups)));
    g.set_current_region(current.map_or(0, |(r, _)| r as i32));
}

/// Day and month names in the language r3cui speaks.
fn locale() -> chrono::Locale {
    chrono::Locale::try_from(i18n::LANGUAGES[i18n::current()].code).unwrap_or(chrono::Locale::en_US)
}
