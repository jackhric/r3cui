//! Putting the model on screen, and the screen-side helpers the session and the demo share.

pub(crate) mod aurora;
pub(crate) mod clock;
pub(crate) mod ease;
pub(crate) mod format;
pub(crate) mod grid;
pub(crate) mod idle;
pub(crate) mod keyboard;
pub(crate) mod language;
pub(crate) mod lava;
pub(crate) mod library;
pub(crate) mod qr;
pub(crate) mod screen;
pub(crate) mod software;
pub(crate) mod wifi;
pub(crate) mod stage;
pub(crate) mod voice;

use crate::i18n;
use crate::Nav;
use crate::Health;
use crate::Playback;
use crate::Control;
use crate::Sys;
use crate::Tracks;
use crate::Cfg;
use crate::Onboard;
use crate::{Kb, Wifi};
use crate::view::screen::Screen;
use crate::PageId;
use crate::remote::wifi::Outcome;
use crate::{AppWindow, Choice, Dot, JoinFail, JoinState, InputRow, KeyAction, KeyMarker, NoInputs as NoInputsView, Notice, Theme, WifiRow};

use crate::app::settings;
use crate::marks;
use crate::app::model::{Model, NoInputs, Reach, Source};
use crate::host::Role;
use r3cui_sdk::api::Health as DriverHealth;
use crate::hardware::backlight;
use crate::app::global::{volume_db, volume_percent};
use crate::view::format::{address_label, band_label, codec_badge, codec_logo, playback_times};
use crate::view::idle::poke;
use crate::view::stage::stage_change;
#[cfg(feature = "device")]
use crate::hardware::frames;

use slint::{ComponentHandle, Model as _, ModelRc, SharedString, VecModel};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub(crate) const VOLUME_OVERLAY: Duration = Duration::from_millis(1800);

thread_local! {
    /// The accent the interface started with: what an input with no colour of its own goes back to.
    static BASE_ACCENT: std::cell::OnceCell<slint::Color> = const { std::cell::OnceCell::new() };
}

thread_local! {
    /// The accent the screen behind the tour has: the current input's, a film's, or the one r3cui started with.
    static OWN_ACCENT: std::cell::Cell<Option<slint::Color>> = const { std::cell::Cell::new(None) };
}

/// Puts the accent on screen: r3cui's own red while the first-run tour is up, whatever the input's is.
pub(crate) fn show_accent(app: &AppWindow) {
    let theme = app.global::<Theme>();
    let accent = if crate::app::onboarding::on_screen() { Some(theme.get_brand()) } else { OWN_ACCENT.get() };
    if let Some(accent) = accent {
        theme.set_accent(accent);
    }
}

/// An input's colour: the one the user gave it, or else the one `settings.json` has for its id.
fn input_accent(input: Option<&crate::app::model::InputEntry>, id: &str) -> Option<slint::Color> {
    let given = input.and_then(|s| s.colour).map(|c| slint::Color::from_rgb_u8(c.rgb.0, c.rgb.1, c.rgb.2));
    given.or_else(|| settings::get().accent_for(id).and_then(parse_color))
}

/// The interface colour. Callable at any time from the UI thread.
pub(crate) fn set_accent(app: &AppWindow, color: slint::Color) {
    app.global::<Theme>().set_accent(color);
}
/// The colour picked from the current poster; while the film is on screen it stands in for the
/// input's accent, and the keys follow it.
pub(crate) fn set_poster_accent(app: &AppWindow, tint: Option<(u8, u8, u8)>) {
    if let Some((r, g, b)) = tint {
        tracing::info!("poster accent #{r:02X}{g:02X}{b:02X}");
    }
    app.global::<Playback>().set_poster_tinted(tint.is_some());
    if let Some((r, g, b)) = tint {
        app.global::<Playback>().set_poster_accent(slint::Color::from_rgb_u8(r, g, b));
    }
    // The poster arrives after the film is already showing, so take the colour up at once.
    let film_on_screen = app.global::<Control>().get_power_on() && app.global::<Playback>().get_staged() && !app.global::<Playback>().get_title().is_empty();
    if film_on_screen && tint.is_some() && std::env::var_os("UC_ACCENT").is_none() {
        set_accent(app, app.global::<Playback>().get_poster_accent());
    }
}
/// `#RRGGBB` or `RRGGBB`.
pub(crate) fn parse_color(s: &str) -> Option<slint::Color> {
    let hex = s.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(hex, 16).ok()?;
    Some(slint::Color::from_rgb_u8((v >> 16) as u8, (v >> 8) as u8, v as u8))
}
/// Fill the picker. `current` beyond the list marks none.
pub(crate) fn show_tracks(weak: &slint::Weak<AppWindow>, rows: Vec<(String, String)>, current: usize) {
    ui(weak, move |app| {
        let rows: Vec<Choice> = rows
            .into_iter()
            .enumerate()
            .map(|(i, (label, detail))| Choice { label: label.into(), detail: detail.into(), checked: i == current, ..Default::default() })
            .collect();
        let focus = rows.iter().position(|r| r.checked).unwrap_or(0) as i32;
        app.global::<Tracks>().set_rows(ModelRc::new(VecModel::from(rows)));
        if app.on_page(PageId::Tracks) {
            app.global::<Nav>().set_focus(focus);
        }
    });
}
thread_local! {
    /// The depth of the Integrations screen last shown, whether its page was on screen then, and whether it was a sheet
    /// over the keypad.
    static SETTINGS_SHOWN: std::cell::Cell<(usize, bool, bool)> = const { std::cell::Cell::new((0, false, false)) };
}

fn choice(r: &crate::app::integrations::Row, section: i32) -> Choice {
    Choice {
        icon: r.icon.into(),
        glyph: r.glyph,
        label: (&r.label).into(),
        detail: (&r.detail).into(),
        value: (&r.value).into(),
        chevron: r.chevron,
        checked: r.checked,
        dot: r.dot,
        danger: r.danger,
        warn: r.warn,
        head: r.head.into(),
        section,
        ..Default::default()
    }
}

/// Draw the Integrations screen on show, keeping the focus where the logic says.
pub(crate) fn show_settings(weak: &slint::Weak<AppWindow>, page: crate::app::integrations::Page) {
    ui(weak, move |app| {
        let mut sections = 0;
        let rows: Vec<Choice> = page
            .rows
            .iter()
            .map(|r| {
                sections += i32::from(!r.head.is_empty());
                choice(r, sections)
            })
            .collect();
        let here = app.on_page(PageId::Integrations);
        let sheet = page.keypad.as_ref().is_some_and(|k| k.sheet);
        // A move between its screens slides like a page, but only one made on it: arriving from the keyboard or
        // another page already slid. A sheet over the keypad opens and closes without moving the keypad.
        let (was_depth, was_here, was_sheet) = SETTINGS_SHOWN.replace((page.depth, here, sheet));
        let moved = page.depth != was_depth;
        if moved && here && was_here && !sheet && !was_sheet {
            app.global::<Nav>().invoke_inner(page.depth > was_depth);
        }
        let cfg = app.global::<Cfg>();
        cfg.set_note(page.note.as_str().into());
        cfg.set_can_reset(page.reset);
        cfg.set_keypad(page.keypad.is_some());
        cfg.set_sheet(sheet);
        if let Some(pad) = &page.keypad {
            let markers: Vec<KeyMarker> = pad.markers.iter().map(|m| KeyMarker { key: m.key, badge: m.badge, mark: m.mark.into() }).collect();
            if !cfg.get_pad_markers().iter().eq(markers.iter().cloned()) {
                cfg.set_pad_markers(ModelRc::new(VecModel::from(markers)));
            }
            cfg.set_pad_key(pad.focused);
            cfg.set_pad_title(pad.title.as_str().into());
            cfg.set_pad_value(pad.value.as_str().into());
            cfg.set_pad_caption(pad.caption.as_str().into());
            cfg.set_pad_row(choice(&pad.row, 0));
        }
        let tiles = grid::tiles(&page.grid);
        let new_screen = moved || cfg.get_title() != page.title.as_str();
        if !new_screen && cfg.get_rows().iter().eq(rows.iter().cloned()) && cfg.get_tiles().iter().eq(tiles.iter().cloned()) {
            return;
        }
        cfg.set_title(page.title.as_str().into());
        cfg.set_rows(ModelRc::new(VecModel::from(rows)));
        cfg.set_columns(grid::COLUMNS as i32);
        cfg.set_tiles(ModelRc::new(VecModel::from(tiles)));
        if new_screen && app.on_page(PageId::Integrations) {
            app.global::<Nav>().set_focus(page.focus as i32);
        }
    });
}
/// A join has ended: on to the Wi-Fi page if it worked, back to the keyboard for a wrong password, otherwise to the
/// page that says why.
pub(crate) fn finish_join(weak: &slint::Weak<AppWindow>, outcome: Outcome) {
    ui(weak, move |app| {
        let wifi = app.global::<Wifi>();
        wifi.set_join_state(JoinState::Idle);
        let failure = match outcome {
            Outcome::Joined => return app.go_to(PageId::Wifi, wifi.get_connect_row()),
            Outcome::WrongPassword => {
                wifi.set_wrong_password(true);
                app.global::<Kb>().invoke_resume();
                if !app.on_page(PageId::Keyboard) {
                    app.go_to(PageId::Keyboard, 0);
                }
                return;
            }
            Outcome::NotFound => JoinFail::NotFound,
            Outcome::TimedOut => JoinFail::TimedOut,
            Outcome::Failed => JoinFail::Failed,
        };
        wifi.set_failure(failure);
        app.go_to(PageId::JoinFailed, wifi.get_retry_row());
    });
}
/// Show the volume overlay and hide it again once the keys have been quiet for a moment.
pub(crate) fn flash_volume(weak: &slint::Weak<AppWindow>, generation: &Arc<AtomicU64>) {
    let mine = generation.fetch_add(1, Ordering::SeqCst) + 1;
    ui(weak, |app| app.global::<Control>().set_volume_overlay(true));
    let (weak, generation) = (weak.clone(), generation.clone());
    tokio::spawn(async move {
        tokio::time::sleep(VOLUME_OVERLAY).await;
        if generation.load(Ordering::SeqCst) == mine {
            ui(&weak, |app| app.global::<Control>().set_volume_overlay(false));
        }
    });
}
pub(crate) fn ui(weak: &slint::Weak<AppWindow>, f: impl FnOnce(AppWindow) + Send + 'static) {
    let weak = weak.clone();
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(app) = weak.upgrade() {
            f(app);
        }
    });
}
pub(crate) fn set_status(weak: &slint::Weak<AppWindow>, connected: bool, s: String) {
    ui(weak, move |app| {
        app.global::<Sys>().set_connected(connected);
        app.global::<Sys>().set_status(s.into());
    });
}
pub(crate) fn render(weak: &slint::Weak<AppWindow>, m: &Model) {
    let m = m.clone();
    ui(weak, move |app| apply(&app, &m));
}
/// A model change that alters what is on screen starts a transition; the playback position
/// ticking along does not count.
#[cfg(feature = "device")]
pub(crate) fn kick_if_changed(m: &Model) {
    use std::hash::{Hash, Hasher};
    thread_local!(static LAST: std::cell::Cell<u64> = const { std::cell::Cell::new(0) });
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (m.volume, m.muted, &m.input, &m.title, m.paused, m.awake, m.power_on, &m.warning, m.scanning, m.wifi.len(), &m.wifi_ssid, m.wifi_link.as_ref().map(|l| (l.rssi, &l.ip, &l.dns))).hash(&mut h);
    format!("{:?}", m.key_light).hash(&mut h);
    m.charging.hash(&mut h);
    let now = h.finish();
    if LAST.with(|l| l.replace(now)) != now {
        frames::kick();
    }
}
/// Push a model into the window. UI thread only.
pub(crate) fn apply(app: &AppWindow, m: &Model) {
    stage_change(app, m, || apply_now(app, m));
}
pub(crate) fn apply_now(app: &AppWindow, m: &Model) {
    #[cfg(feature = "device")]
    kick_if_changed(m);
    let now = crate::clock::now();
    app.global::<Sys>().set_clock(crate::clock::short(&now, crate::clock::state().h24).into());
    if std::env::var_os("UC_ACCENT").is_none() {
        let film_on_screen = m.power_on && m.staged && !m.title.is_empty() && app.global::<Playback>().get_poster_tinted();
        let base = BASE_ACCENT.with(|b| *b.get_or_init(|| app.global::<Theme>().get_accent()));
        let accent = if film_on_screen { app.global::<Playback>().get_poster_accent() } else { input_accent(m.inputs.iter().find(|s| s.id == m.input), &m.input).unwrap_or(base) };
        OWN_ACCENT.set(Some(accent));
        show_accent(app);
    }
    app.global::<Sys>().set_awake(m.awake);
    app.global::<Control>().set_power_on(m.power_on);
    backlight::set_requested(m.key_light);
    app.global::<Sys>().set_battery(m.battery);
    set_charging(app, m.charging);
    // Shown as 0-100 of the volume limit; the dB figure stays the device's own.
    app.global::<Control>().set_volume(volume_percent(m.volume, m.volume_max));
    app.global::<Control>().set_volume_db(volume_db(m.volume).into());
    app.global::<Control>().set_muted(m.muted);
    app.global::<Control>().set_has_volume(m.has_volume);
    app.global::<Control>().set_volume_notice(notice(Role::Volume, &m.volume_reach));
    app.global::<Control>().set_power_notice(notice(Role::Power, &m.power_reach));
    app.global::<Control>().set_voice_notice(notice(Role::Voice, &m.voice_reach));

    let name = m.inputs.iter().find(|s| s.id == m.input).map_or(m.input.as_str(), |s| s.name.as_str());
    app.global::<Control>().set_input(name.into());
    app.global::<Control>().set_switching(m.switching);
    app.global::<Control>().set_app(m.app.as_str().into());
    let icon = m.inputs.iter().find(|s| s.id == m.input).map_or_else(|| marks::guess(&m.input).path, |s| s.icon);
    app.global::<Control>().set_input_generic(icon == marks::GENERIC.path);
    app.global::<Control>().set_input_icon(icon.into());
    let current = m.inputs.iter().position(|s| s.id == m.input).map_or(-1, |i| i as i32);
    let rows: Vec<InputRow> =
        m.inputs.iter().map(|s| InputRow { id: (&s.id).into(), name: (&s.name).into(), icon: s.icon.into() }).collect();
    if app.global::<Control>().get_inputs().iter().ne(rows.iter().cloned()) {
        app.global::<Control>().set_inputs(ModelRc::new(VecModel::from(rows)));
    }
    app.global::<Control>().set_input_index(current);
    let inputs: Vec<Choice> = m
        .inputs
        .iter()
        .enumerate()
        .map(|(i, s)| Choice { label: (&s.name).into(), icon: s.icon.into(), checked: i as i32 == current, ..Default::default() })
        .collect();
    if app.global::<Control>().get_input_choices().iter().ne(inputs.iter().cloned()) {
        app.global::<Control>().set_input_choices(ModelRc::new(VecModel::from(inputs)));
    }
    let accents: Vec<slint::Color> = m.inputs.iter().map(|s| input_accent(Some(s), &s.id).unwrap_or(slint::Color::from_argb_u8(0, 0, 0, 0))).collect();
    if app.global::<Onboard>().get_input_accents().iter().ne(accents.iter().copied()) {
        app.global::<Onboard>().set_input_accents(ModelRc::new(VecModel::from(accents)));
    }
    app.global::<Control>().set_no_inputs(no_inputs(&m.no_inputs));
    app.global::<Control>().set_has_voice(m.has_voice);
    let actions: Vec<KeyAction> = m.holds.iter().map(|h| KeyAction { key: h.key.key_text(), name: (&h.name).into(), mark: h.mark.into() }).collect();
    if app.global::<Control>().get_key_actions().iter().ne(actions.iter().cloned()) {
        app.global::<Control>().set_key_actions(ModelRc::new(VecModel::from(actions)));
    }
    voice::show(app, m.voice.as_ref());

    app.global::<Wifi>().set_name(m.wifi_ssid.as_str().into());
    let entries = wifi::entries(&m.wifi_saved, &m.wifi);
    let rows: Vec<WifiRow> = entries.iter().map(|e| wifi::wifi_row(e.network)).collect();
    if app.global::<Wifi>().get_rows().iter().ne(rows.iter().cloned()) {
        app.global::<Wifi>().set_rows(ModelRc::new(VecModel::from(rows)));
    }
    let networks: Vec<Choice> = entries.iter().map(wifi::network_choice).collect();
    if app.global::<Wifi>().get_choices().iter().ne(networks.iter().cloned()) {
        app.global::<Wifi>().set_choices(ModelRc::new(VecModel::from(networks)));
    }
    let current = m.wifi_saved.iter().find(|n| n.connected).and_then(|n| n.id);
    let (details, info) = wifi::details(m.wifi_link.as_ref(), current.is_some());
    if app.global::<Wifi>().get_details().iter().ne(details.iter().cloned()) {
        app.global::<Wifi>().set_details(ModelRc::new(VecModel::from(details)));
    }
    app.global::<Wifi>().set_info_count(info);
    app.global::<Wifi>().set_current_id(current.map_or(-1, |id| id as i32));
    app.global::<Wifi>().set_signal_bars(m.wifi_link.as_ref().map_or(0, |link| link.bars()));
    app.global::<Wifi>().set_band_label(band_label(&m.wifi_band).unwrap_or_default().into());
    app.global::<Wifi>().set_scanning(m.scanning);
    app.global::<Health>().set_warning(m.warning.as_str().into());

    app.global::<Playback>().set_staged(m.staged);
    app.global::<Playback>().set_title(m.title.as_str().into());
    app.global::<Playback>().set_sub(m.media_sub.as_str().into());
    app.global::<Playback>().set_paused(m.paused);
    let known = m.duration > 0.0;
    let times = known.then(|| playback_times(m.position, m.duration, now, crate::clock::state().h24));
    app.global::<Playback>().set_progress(if known { (m.position / m.duration) as f32 } else { 0.0 });
    app.global::<Playback>().set_elapsed(times.as_ref().map_or_else(SharedString::new, |t| t.elapsed.as_str().into()));
    app.global::<Playback>().set_time_left(times.as_ref().map_or_else(SharedString::new, |t| t.left.as_str().into()));
    app.global::<Playback>().set_ends_at(times.as_ref().map_or_else(SharedString::new, |t| t.ends_at.as_str().into()));
    let (logo, label) = codec_badge(&m.media_format);
    let mark = codec_logo(app, logo);
    app.global::<Playback>().set_format(mark);
    app.global::<Playback>().set_format_label(label.into());
}

/// What a notice about a global control role says it is missing, and what to set up.
fn named(role: Role) -> (&'static str, &'static str) {
    match role {
        Role::Volume => (i18n::tr("No volume control"), i18n::tr("Set up volume")),
        Role::Source => (i18n::tr("No inputs found"), i18n::tr("Set up your inputs")),
        Role::Power => (i18n::tr("No power control"), i18n::tr("Set up power")),
        Role::Voice => (i18n::tr("No voice assistant"), i18n::tr("Set up voice")),
    }
}

/// Where in the menu to go, and what to do there.
fn go_in(task: &str, place: &str) -> String {
    i18n::trf("{} in\nMenu › Integrations › {}", &[&task, &place])
}

fn global_place() -> &'static str {
    i18n::tr("Global control")
}
/// Where the menu keeps the inputs, and the row that makes one.
pub(crate) fn inputs_place() -> &'static str {
    i18n::tr("Inputs")
}
pub(crate) fn add_input() -> &'static str {
    i18n::tr("Add input")
}
fn show_inputs_row() -> &'static str {
    i18n::tr("Show inputs")
}

/// A status as a person would say it: the driver's own words when it gave some.
pub(crate) fn status_word(status: &r3cui_sdk::api::Status) -> String {
    if !status.detail.is_empty() {
        return status.detail.clone();
    }
    match status.health {
        DriverHealth::Connecting => i18n::tr("Connecting"),
        DriverHealth::Up => i18n::tr("Connected"),
        DriverHealth::Down => i18n::tr("Unreachable"),
        DriverHealth::NotSetUp => i18n::tr("Not set up"),
        DriverHealth::NotPaired => i18n::tr("Needs pairing"),
    }
    .to_string()
}

/// Why the integration something relies on cannot serve it, and its status dot.
fn trouble(source: &Source) -> (String, Dot) {
    let Source { name, address, status, .. } = source;
    let place = address.as_deref().map_or_else(|| name.clone(), address_label);
    match status.health {
        DriverHealth::Down => (i18n::trf("Can't connect to {},\nis it online?", &[&place]), Dot::Down),
        DriverHealth::Connecting | DriverHealth::Up => (i18n::trf("Connecting to {}…", &[&place]), Dot::Unknown),
        DriverHealth::NotSetUp | DriverHealth::NotPaired => (i18n::trf("Finish setting up {}", &[&name]), Dot::Unknown),
    }
}

fn source_notice(role: Role, source: &Source) -> Notice {
    let (message, dot) = trouble(source);
    Notice { shown: true, headline: named(role).0.into(), message: message.into(), icon: source.icon.into(), dot }
}

/// A volume, power or voice key's notice: shown, in place of what the key does, while the role cannot be used.
fn notice(role: Role, reach: &Reach) -> Notice {
    let (headline, what) = named(role);
    match reach {
        Reach::Ready => Notice::default(),
        Reach::NotSetUp => Notice { shown: true, headline: headline.into(), message: go_in(what, global_place()).into(), ..Default::default() },
        Reach::Source(source) => source_notice(role, source),
    }
}

/// The empty Inputs page: why there is nothing to pick, and the row that leads to the fix.
fn no_inputs(why: &NoInputs) -> NoInputsView {
    let headline = named(Role::Source).0;
    let notice = |message: String| Notice { shown: true, headline: headline.into(), message: message.into(), ..Default::default() };
    match why {
        NoInputs::No => NoInputsView::default(),
        NoInputs::Nothing => {
            let assign = go_in(i18n::tr("Assign a source, like an AV receiver,"), global_place());
            let make = go_in(i18n::tr("Or make a basic input by hand"), inputs_place());
            NoInputsView { notice: notice(i18n::trf("{}\n\n{}\n(not recommended)", &[&assign, &make])), row: add_input().into(), ..Default::default() }
        }
        NoInputs::Hidden => NoInputsView { notice: notice(go_in(i18n::tr("Show an input"), inputs_place())), row: show_inputs_row().into(), ..Default::default() },
        NoInputs::Source(source) => {
            NoInputsView { notice: source_notice(Role::Source, source), row: source.name.as_str().into(), value: status_word(&source.status).into() }
        }
    }
}

/// The remote went on its charger or came off it.
pub(crate) fn set_charging(app: &AppWindow, charging: bool) {
    let sys = app.global::<Sys>();
    if charging != sys.get_charging() {
        // Put on the charger: show the battery, and start counting down to dark from now.
        sys.set_charge_card(charging);
        if charging {
            poke();
        } else {
            sys.set_resting(false);
        }
    }
    sys.set_charging(charging);
}
