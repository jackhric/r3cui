//! The Language page's list and the menu's line for it, and switching what r3cui speaks.

use crate::i18n::{self, LANGUAGES};
use crate::view::ui;
use crate::{AppWindow, Choice, Lang};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::Cell;

thread_local! {
    /// The language the list was last drawn in, so it is drawn once a change.
    static DRAWN: Cell<Option<usize>> = const { Cell::new(None) };
}

/// Speaks `index` from now on: Rust's words at once, Slint's on the UI thread.
pub(crate) fn speak(weak: &slint::Weak<AppWindow>, index: usize) {
    i18n::set(index);
    ui(weak, |_| i18n::apply());
}

pub(crate) fn show(weak: &slint::Weak<AppWindow>) {
    let current = i18n::current();
    ui(weak, move |app| {
        if DRAWN.get() == Some(current) {
            return;
        }
        DRAWN.set(Some(current));
        let rows: Vec<Choice> = LANGUAGES
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let name = i18n::tr(l.english);
                // Its name once: under its own name only when the two differ.
                let detail = match (l.reviewed, name == l.native) {
                    (true, true) => String::new(),
                    (true, false) => name.to_string(),
                    (false, true) => i18n::tr("Draft translation").to_string(),
                    (false, false) => i18n::trf("{} · draft translation", &[&name]),
                };
                Choice { label: l.native.into(), detail: detail.into(), checked: i == current, ..Default::default() }
            })
            .collect();
        let lang = app.global::<Lang>();
        lang.set_rows(ModelRc::new(VecModel::from(rows)));
        lang.set_current(LANGUAGES[current].native.into());
        lang.set_current_row(current as i32);
    });
}
