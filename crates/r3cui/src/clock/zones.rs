//! The time zones to pick from, by region then city: the core's list of names when it gives one, or chrono-tz's.

use crate::i18n;
use chrono::{DateTime, Offset, Utc};
use chrono_tz::Tz;

/// The IANA areas a person looks under, in the order shown. Other names (`Etc/GMT+5`, `US/Eastern`) are aliases of these.
const REGIONS: [&str; 10] = ["Africa", "America", "Antarctica", "Arctic", "Asia", "Atlantic", "Australia", "Europe", "Indian", "Pacific"];
const UTC: &str = "UTC";

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Region {
    /// The IANA area, or `UTC`.
    pub key: &'static str,
    pub zones: Vec<Zone>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Zone {
    pub name: String,
    pub tz: Tz,
}

/// The regions the names fall in, each city once and in order. A name chrono-tz does not know is left out: r3cui could
/// not show its time.
pub(crate) fn group(names: impl IntoIterator<Item = String>) -> Vec<Region> {
    let mut regions: Vec<Region> = REGIONS.iter().chain([&UTC]).map(|&key| Region { key, zones: Vec::new() }).collect();
    for name in names {
        let Ok(tz) = name.parse::<Tz>() else { continue };
        let key = if name == UTC { UTC } else { name.split_once('/').map_or("", |(area, _)| area) };
        if let Some(region) = regions.iter_mut().find(|r| r.key == key) {
            region.zones.push(Zone { name, tz });
        }
    }
    for region in &mut regions {
        region.zones.sort_by(|a, b| (city(&a.name), &a.name).cmp(&(city(&b.name), &b.name)));
        region.zones.dedup_by(|a, b| a.name == b.name);
    }
    regions.retain(|r| !r.zones.is_empty());
    regions
}

/// Every zone chrono-tz knows, for when there is no core to ask.
pub(crate) fn builtin() -> Vec<String> {
    chrono_tz::TZ_VARIANTS.iter().map(|tz| tz.name().to_string()).collect()
}

/// Where in `regions` a zone is: its region and its row there.
pub(crate) fn find(regions: &[Region], name: &str) -> Option<(usize, usize)> {
    regions.iter().enumerate().find_map(|(r, region)| region.zones.iter().position(|z| z.name == name).map(|z| (r, z)))
}

/// `America/Argentina/Buenos_Aires` is Buenos Aires.
pub(crate) fn city(name: &str) -> String {
    name.rsplit('/').next().unwrap_or(name).replace('_', " ")
}

/// What lies between the region and the city, `Argentina` for `America/Argentina/Buenos_Aires`; empty for most.
pub(crate) fn area(name: &str) -> String {
    let parts: Vec<&str> = name.split('/').collect();
    if parts.len() > 2 { parts[1..parts.len() - 1].join(", ").replace('_', " ") } else { String::new() }
}

pub(crate) fn region_label(key: &'static str) -> &'static str {
    match key {
        "Africa" => i18n::tr("Africa"),
        "America" => i18n::tr("Americas"),
        "Antarctica" => i18n::tr("Antarctica"),
        "Arctic" => i18n::tr("Arctic"),
        "Asia" => i18n::tr("Asia"),
        "Atlantic" => i18n::tr("Atlantic Ocean"),
        "Australia" => i18n::tr("Australia"),
        "Europe" => i18n::tr("Europe"),
        "Indian" => i18n::tr("Indian Ocean"),
        "Pacific" => i18n::tr("Pacific Ocean"),
        _ => key,
    }
}

/// `UTC+5:30`, `UTC−3`, `UTC`: the zone's offset at `at`, summer time and all.
pub(crate) fn offset_label(tz: Tz, at: DateTime<Utc>) -> String {
    let secs = at.with_timezone(&tz).offset().fix().local_minus_utc();
    if secs == 0 {
        return UTC.to_string();
    }
    let (sign, secs) = if secs < 0 { ('−', -secs) } else { ('+', secs) };
    match secs % 3600 / 60 {
        0 => format!("{UTC}{sign}{}", secs / 3600),
        m => format!("{UTC}{sign}{}:{m:02}", secs / 3600),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn names_fall_into_regions_by_city_and_aliases_are_left_out() {
        let regions = group(names(&["Europe/Paris", "US/Eastern", "Europe/Amsterdam", "UTC", "Etc/GMT+5", "Mars/Olympus", "America/Argentina/Buenos_Aires", "Europe/Paris"]));
        let keys: Vec<&str> = regions.iter().map(|r| r.key).collect();
        assert_eq!(keys, ["America", "Europe", "UTC"]);
        let europe: Vec<&str> = regions[1].zones.iter().map(|z| z.name.as_str()).collect();
        assert_eq!(europe, ["Europe/Amsterdam", "Europe/Paris"]);
        assert_eq!(find(&regions, "Europe/Paris"), Some((1, 1)));
        assert_eq!(find(&regions, "US/Eastern"), None);
    }

    #[test]
    fn every_builtin_name_parses_and_the_regions_are_full() {
        let regions = group(builtin());
        assert_eq!(regions.len(), REGIONS.len() + 1);
        assert!(regions.iter().map(|r| r.zones.len()).sum::<usize>() > 300);
    }

    #[test]
    fn a_zone_is_named_by_its_city_and_area() {
        assert_eq!(city("America/Argentina/Buenos_Aires"), "Buenos Aires");
        assert_eq!(area("America/Argentina/Buenos_Aires"), "Argentina");
        assert_eq!(area("Europe/Paris"), "");
        assert_eq!(city(UTC), UTC);
    }

    #[test]
    fn offsets_follow_summer_time_and_keep_half_hours() {
        let winter = Utc.with_ymd_and_hms(2026, 1, 15, 12, 0, 0).unwrap();
        let summer = Utc.with_ymd_and_hms(2026, 7, 15, 12, 0, 0).unwrap();
        assert_eq!(offset_label(chrono_tz::Europe::Copenhagen, winter), "UTC+1");
        assert_eq!(offset_label(chrono_tz::Europe::Copenhagen, summer), "UTC+2");
        assert_eq!(offset_label(chrono_tz::Asia::Kolkata, summer), "UTC+5:30");
        assert_eq!(offset_label(chrono_tz::America::Argentina::Buenos_Aires, summer), "UTC−3");
        assert_eq!(offset_label(chrono_tz::UTC, summer), "UTC");
    }
}
