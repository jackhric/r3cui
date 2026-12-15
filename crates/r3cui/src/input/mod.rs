//! Physical-button model. On the device these come from evdev; on the desktop the keyboard stands in
//! for them. Both feed the same `Button` → command routing.
#[cfg(feature = "device")]
pub(crate) mod evdev;
pub(crate) mod inject;
pub(crate) mod slider;
use crate::Nav;
use crate::Wifi;
use crate::Kb;
use crate::{AppWindow, InputKind, JoinState, KbPurpose, KeyCell, KeyGlyph, QuickCell};
use crate::app::UiAction;
use crate::view::keyboard;
use slint::{ComponentHandle, Model as _, ModelRc, VecModel};
use std::cell::RefCell;
use std::rc::Rc;
use tokio::sync::mpsc;

use buttons::Button;

/// A key from the desktop keyboard (or a script): a remote button when it stands for one, otherwise a demo toggle.
pub(crate) fn key_action(text: &str) -> Option<UiAction> {
    match Button::from_key(text) {
        Some(b) => Some(UiAction::Button(b)),
        None => text.chars().next().map(UiAction::DemoKey),
    }
}

/// Brings a model to `rows`, touching only the rows that differ unless their number changed.
fn sync<T: Clone + PartialEq + 'static>(model: &VecModel<T>, rows: Vec<T>) {
    if model.row_count() != rows.len() {
        model.set_vec(rows);
        return;
    }
    for (i, row) in rows.into_iter().enumerate() {
        if model.row_data(i).as_ref() != Some(&row) {
            model.set_row_data(i, row);
        }
    }
}

/// The keyboard lives on the UI thread: every d-pad press must redraw at once, with no round trip.
pub(crate) fn wire_keyboard(app: &AppWindow, tx: mpsc::UnboundedSender<UiAction>) {
    let kb = Rc::new(RefCell::new(keyboard::Keyboard::new()));
    let weak = app.as_weak();
    // The models live as long as the window and change row by row, so a key that gains the focus is the same key
    // that animates, and the quick strip can follow the focus.
    let (keys, quick_keys) = (Rc::new(VecModel::<KeyCell>::default()), Rc::new(VecModel::<QuickCell>::default()));
    app.global::<Kb>().set_keys(ModelRc::from(keys.clone()));
    app.global::<Kb>().set_quick(ModelRc::from(quick_keys.clone()));
    let after = Rc::new({
        let kb = kb.clone();
        move |outcome: keyboard::Outcome| {
            let Some(app) = weak.upgrade() else { return };
            let state = app.global::<Kb>();
            let kb = kb.borrow();
            let cells: Vec<KeyCell> = kb
                .cells()
                .into_iter()
                .map(|c| KeyCell {
                    label: c.label.into(),
                    glyph: match c.kind {
                        keyboard::Kind::Shift => KeyGlyph::Shift,
                        keyboard::Kind::Delete => KeyGlyph::Delete,
                        _ => KeyGlyph::None,
                    },
                    row: c.row as i32,
                    x: c.x,
                    w: c.w,
                    focused: c.focused,
                    style: c.style,
                })
                .collect();
            let quick: Vec<QuickCell> = kb.quick().into_iter().map(|(label, focused)| QuickCell { label: label.into(), focused }).collect();
            sync(&keys, cells);
            sync(&quick_keys, quick);
            state.set_text(kb.shown().into());
            state.set_has_eye(kb.has_eye());
            state.set_revealed(kb.revealed());
            state.set_eye_focused(kb.eye_focused());
            drop(kb);
            match outcome {
                keyboard::Outcome::Stay => {}
                keyboard::Outcome::Leave => app.global::<Nav>().invoke_back(),
                keyboard::Outcome::Done(server) if state.get_purpose() == KbPurpose::TimeServer => {
                    let _ = tx.send(UiAction::Clock(clock::Action::Server(server)));
                    app.global::<Nav>().invoke_back();
                }
                keyboard::Outcome::Done(text) if state.get_purpose() != KbPurpose::WifiPassword => {
                    let _ = tx.send(UiAction::Integrations(crate::app::Settings::Text(text)));
                }
                keyboard::Outcome::Done(password) => {
                    let target = app.global::<Wifi>().get_target();
                    app.global::<Wifi>().set_wrong_password(false);
                    app.global::<Wifi>().set_join_state(JoinState::Joining);
                    let _ = tx.send(UiAction::WifiJoin { ssid: target.ssid.into(), hex: target.ssid_hex.into(), password, saved: target.saved.then_some(target.id as i64) });
                }
            }
        }
    });
    after(keyboard::Outcome::Stay);
    app.global::<Kb>().on_reset({
        let (kb, after, weak) = (kb.clone(), after.clone(), app.as_weak());
        move || {
            let Some(app) = weak.upgrade() else { return };
            kb.borrow_mut().reset();
            app.global::<Kb>().set_kind(InputKind::Password);
            app.global::<Kb>().set_session(app.global::<Kb>().get_session() + 1);
            after(keyboard::Outcome::Stay);
        }
    });
    app.global::<Kb>().on_start({
        let (kb, after, weak) = (kb.clone(), after.clone(), app.as_weak());
        move |text| {
            let Some(app) = weak.upgrade() else { return };
            let state = app.global::<Kb>();
            let kind = state.get_kind();
            match state.get_purpose() {
                KbPurpose::Code => kb.borrow_mut().start(kind, state.get_min_len().max(0) as usize, keyboard::Action::Pair, &text),
                _ => kb.borrow_mut().start(kind, 0, keyboard::Action::for_kind(kind), &text),
            }
            state.set_session(state.get_session() + 1);
            after(keyboard::Outcome::Stay);
        }
    });
    app.global::<Kb>().on_nav({
        let (kb, after) = (kb.clone(), after.clone());
        move |name| {
            let outcome = kb.borrow_mut().key(name);
            after(outcome);
        }
    });
    app.global::<Kb>().on_tap_quick({
        let (kb, after) = (kb.clone(), after.clone());
        move |index| {
            let outcome = kb.borrow_mut().tap_quick(index.max(0) as usize);
            after(outcome);
        }
    });
    app.global::<Kb>().on_resume({
        let (kb, after) = (kb.clone(), after.clone());
        move || {
            kb.borrow_mut().focus_delete();
            after(keyboard::Outcome::Stay);
        }
    });
    app.global::<Kb>().on_tap_eye({
        let (kb, after) = (kb.clone(), after.clone());
        move || {
            let outcome = kb.borrow_mut().tap_eye();
            after(outcome);
        }
    });
    app.global::<Kb>().on_tap(move |index| {
        let outcome = kb.borrow_mut().tap(index.max(0) as usize);
        after(outcome);
    });
}
