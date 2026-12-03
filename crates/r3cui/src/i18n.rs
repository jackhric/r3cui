//! The languages r3cui speaks and the one it speaks now. Slint's `@tr` and Rust's `tr` read the same gettext files,
//! `translations/<code>/LC_MESSAGES/r3cui-ui.po`, keyed by the English: Slint's are bundled by `slint-build`, Rust's are
//! a table `build.rs` writes. `scripts/i18n.py` gathers the strings of both into those files.

use std::fmt::Display;
use std::sync::atomic::{AtomicUsize, Ordering};

mod tables {
    include!(concat!(env!("OUT_DIR"), "/translations.rs"));
}

pub(crate) struct Language {
    /// As the core spells it: `de_DE`, `de_CH`.
    pub(crate) code: &'static str,
    /// Its own name for itself, which is how a reader of it finds it in a list.
    pub(crate) native: &'static str,
    /// Its name in English, put through `tr` for the list's second line.
    pub(crate) english: &'static str,
    /// A native speaker has checked it; until then the list calls it a draft.
    pub(crate) reviewed: bool,
}

const fn draft(code: &'static str, native: &'static str, english: &'static str) -> Language {
    Language { code, native, english, reviewed: false }
}

/// English, then the languages of Unfolded Circle's own UI.
pub(crate) const LANGUAGES: [Language; 14] = [
    Language { code: "en_US", native: "English", english: "English", reviewed: true },
    draft("da_DK", "Dansk", "Danish"),
    draft("de_DE", "Deutsch", "German"),
    draft("de_CH", "Deutsch (Schweiz)", "Swiss German"),
    draft("es_ES", "Español", "Spanish"),
    draft("fr_FR", "Français", "French"),
    draft("it_IT", "Italiano", "Italian"),
    draft("hu_HU", "Magyar", "Hungarian"),
    draft("nl_NL", "Nederlands", "Dutch"),
    draft("no_NO", "Norsk", "Norwegian"),
    draft("pl_PL", "Polski", "Polish"),
    draft("pt_PT", "Português", "Portuguese"),
    draft("fi_FI", "Suomi", "Finnish"),
    draft("sv_SE", "Svenska", "Swedish"),
];
const ENGLISH: usize = 0;

static CURRENT: AtomicUsize = AtomicUsize::new(ENGLISH);

pub(crate) fn current() -> usize {
    CURRENT.load(Ordering::Relaxed)
}

/// The language for a code the core gives: the same, else the first with its two letters (`de` is German, `en_GB`
/// English).
pub(crate) fn find(code: &str) -> Option<usize> {
    let letters = |c: &str| c.split('_').next().unwrap_or_default().to_ascii_lowercase();
    LANGUAGES.iter().position(|l| l.code.eq_ignore_ascii_case(code)).or_else(|| LANGUAGES.iter().position(|l| letters(l.code) == letters(code)))
}

/// Rust's `tr` speaks `index` from now on; `apply` makes Slint's follow, on the UI thread.
pub(crate) fn set(index: usize) {
    CURRENT.store(index.min(LANGUAGES.len() - 1), Ordering::Relaxed);
}

/// Points Slint's `@tr` at the current language. A language with no translations yet shows the English.
pub(crate) fn apply() {
    let code = if current() == ENGLISH { "en" } else { LANGUAGES[current()].code };
    if slint::select_bundled_translation(code).is_err() {
        let _ = slint::select_bundled_translation("en");
    }
}

/// `english` in the current language, or as it is when there is no translation of it.
pub(crate) fn tr(english: &'static str) -> &'static str {
    translate(LANGUAGES[current()].code, english)
}

/// `tr`, with each `{}` filled from `args` in turn and each `{n}` from `args[n]`, so a translation can reorder them.
/// `{{` and `}}` are braces.
pub(crate) fn trf(english: &'static str, args: &[&dyn Display]) -> String {
    fill(tr(english), args)
}

fn translate(code: &str, english: &'static str) -> &'static str {
    tables::TABLES
        .iter()
        .find(|(c, _)| *c == code)
        .and_then(|(_, pairs)| pairs.binary_search_by(|(e, _)| e.cmp(&english)).ok().map(|i| pairs[i].1))
        .unwrap_or(english)
}

fn fill(template: &str, args: &[&dyn Display]) -> String {
    let (mut out, mut next, mut chars) = (String::new(), 0, template.chars().peekable());
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                out.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                out.push('}');
            }
            '{' => {
                let mut digits = String::new();
                while let Some(d) = chars.next_if(char::is_ascii_digit) {
                    digits.push(d);
                }
                if chars.next_if_eq(&'}').is_none() {
                    out.push('{');
                    out.push_str(&digits);
                    continue;
                }
                let index = digits.parse().unwrap_or_else(|_| {
                    next += 1;
                    next - 1
                });
                if let Some(arg) = args.get(index) {
                    out.push_str(&arg.to_string());
                }
            }
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_core_code_finds_its_language_or_one_with_its_letters() {
        assert_eq!(find("de_CH").map(|i| LANGUAGES[i].native), Some("Deutsch (Schweiz)"));
        assert_eq!(find("de").map(|i| LANGUAGES[i].code), Some("de_DE"));
        assert_eq!(find("en_GB"), Some(ENGLISH));
        assert_eq!(find("ja_JP"), None);
    }

    #[test]
    fn arguments_go_in_order_or_where_a_translation_moves_them() {
        assert_eq!(fill("Battery {}% · needs {}%", &[&40, &50]), "Battery 40% · needs 50%");
        assert_eq!(fill("{1} before {0}", &[&"a", &"b"]), "b before a");
        assert_eq!(fill("{{literal}} {}", &[&1]), "{literal} 1");
        assert_eq!(fill("no {x} here", &[&1]), "no {x} here");
    }

    #[test]
    fn a_string_without_a_translation_stays_english() {
        assert_eq!(translate("de_DE", "No such string anywhere"), "No such string anywhere");
        assert_eq!(translate("xx_XX", "System"), "System");
    }

    #[test]
    fn every_language_is_one_the_core_can_name() {
        for l in &LANGUAGES {
            let (letters, country) = l.code.split_once('_').unwrap();
            assert!(letters.len() == 2 && letters.chars().all(|c| c.is_ascii_lowercase()), "{}", l.code);
            assert!(country.len() == 2 && country.chars().all(|c| c.is_ascii_uppercase()), "{}", l.code);
        }
    }
}
