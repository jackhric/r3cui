//! Settings → Integrations: the drivers set up, global control, and the inputs with their slots. Every screen is a
//! list drawn from the host and the driver specs, so a new driver needs no new screen. This is the logic alone: it
//! says what to show and what to do, and the session does it.

use crate::i18n;
use crate::{Dot, InputKind, KeyBadge, NavKey, PhysicalKey, RowGlyph};
use r3cui_sdk::api::{Field, FieldKind, Health, PairError, Paired, Spec, Target, TargetKind};
use crate::app::keypad::{self, Place};
use crate::host::{Binding, HoldAction, Host, Input, KnownTargets, Modules, Role, Slot};
use crate::input::Button;
use crate::view::{add_input, inputs_place, status_word};
use crate::app::global::own_mark;
use crate::app::swatch::{self, SWATCHES};
use crate::marks;

#[derive(Debug, Clone, PartialEq)]
enum Screen {
    Root,
    Manage,
    Global,
    PickRole(Role),
    Driver(String),
    PickField { driver: String, key: &'static str },
    Remove(String),
    Add,
    Inputs,
    Input(String),
    AddInput,
    DeleteInput(String),
    PickIcon(Marked),
    PickColour(String),
    PickSlot { input: Slotted, slot: Slot },
    Pairing(String),
    /// The keypad: every key of the remote, to pick the one to give an action.
    Keys,
    /// What holding one key does, over the keypad.
    KeyAction(Button),
    /// The scripts, buttons or scenes to run when the key is held.
    PickAction { key: Button, kind: TargetKind },
}

/// Whose mark the icon picker sets.
#[derive(Debug, Clone, PartialEq)]
enum Marked {
    Input(String),
    Hold(Button),
}

/// Whose slot a picker fills.
#[derive(Debug, Clone, PartialEq)]
enum Slotted {
    Input(String),
    /// The input being added, not made yet.
    New,
}

/// The input being added, until it is made.
#[derive(Debug, Clone, Default, PartialEq)]
struct Draft {
    name: String,
    remote: Option<String>,
    ui: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Row {
    /// A driver's mark, as SVG path data.
    pub icon: &'static str,
    pub glyph: RowGlyph,
    pub label: String,
    pub detail: String,
    pub value: String,
    pub chevron: bool,
    pub checked: bool,
    pub dot: Dot,
    /// Erases or removes something: red.
    pub danger: bool,
    /// The detail is a warning.
    pub warn: bool,
    /// The caption of the section this row starts; empty for none.
    pub head: &'static str,
}

/// One tile of a picker that is a grid: a mark, or a colour.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct GridItem {
    /// The caption of the section it is in; empty for none.
    pub section: &'static str,
    pub name: &'static str,
    /// SVG path data; a colour's tile has none.
    pub mark: &'static str,
    pub colour: Option<(u8, u8, u8)>,
    pub checked: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Page {
    pub title: String,
    pub rows: Vec<Row>,
    /// A line over the rows, in the warning colour.
    pub note: String,
    /// The header's round button clears global control.
    pub reset: bool,
    /// The keypad, when this screen is it or sits over it.
    pub keypad: Option<Keypad>,
    /// The screen is a grid of these instead of rows.
    pub grid: Vec<GridItem>,
    pub focus: usize,
    /// How many screens deep: the page slides as this changes.
    pub depth: usize,
}

/// The keypad's own content. An action screen over it takes the page's title and rows, so the keypad keeps these.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Keypad {
    pub focused: PhysicalKey,
    pub markers: Vec<Marker>,
    /// An action screen is over it.
    pub sheet: bool,
    pub title: String,
    pub value: String,
    pub caption: String,
    pub row: Row,
}

/// What a key of the photo wears.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Marker {
    pub key: PhysicalKey,
    pub badge: KeyBadge,
    /// The action's mark as path data; a lock has none.
    pub mark: &'static str,
}

/// Where a pairing has got to.
#[derive(Debug, Clone, Default, PartialEq)]
enum Phase {
    /// The device is being contacted.
    #[default]
    Starting,
    /// The device shows its code; the keyboard is up, or was and was left.
    Waiting,
    Checking,
    Failed(String),
}

fn code_title() -> &'static str {
    i18n::tr("Pairing code")
}
fn name_caption() -> &'static str {
    i18n::tr("Name")
}
fn code_caption() -> &'static str {
    i18n::tr("Shown on the device")
}
fn code_wrong() -> &'static str {
    i18n::tr("Wrong code, try again")
}

/// What the keyboard types for a setup field. A target field is picked from a list, never typed.
fn input_kind(kind: FieldKind) -> InputKind {
    match kind {
        FieldKind::Url => InputKind::Url,
        FieldKind::Email => InputKind::Email,
        FieldKind::Secret | FieldKind::Credential => InputKind::Password,
        FieldKind::Text | FieldKind::Port | FieldKind::Target(_) | FieldKind::Toggle => InputKind::Text,
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum Effect {
    Stay,
    Apply(Modules),
    /// Fetch what a target field can point at from `driver`; `targets_loaded` brings them.
    Load { driver: String, kind: TargetKind },
    Text { title: String, caption: String, text: String, kind: InputKind },
    /// The keyboard for a pairing code of `len` characters.
    Code { title: String, caption: String, len: usize },
    /// Start pairing `driver`, once `apply` (if any) has restarted it with what it needs.
    Pair { driver: String, apply: Option<Modules> },
    /// Give the code to the pairing under way.
    Finish { code: String },
    Leave,
    /// Open the configurator's page.
    OpenConfigurator,
}

#[derive(Debug, Clone, PartialEq)]
enum Editing {
    Field { driver: String, key: &'static str },
    Name(String),
    Hold(Button),
    NewName,
    Code,
}

#[derive(Default)]
pub(crate) struct Integrations {
    /// The screens open, each with its focused row.
    stack: Vec<(Screen, usize)>,
    /// What the open picker offers; `None` while loading.
    targets: Option<Vec<Target>>,
    /// `targets` is the list this driver gave last time, not a fresh one.
    saved: Option<String>,
    known: KnownTargets,
    editing: Option<Editing>,
    phase: Phase,
    draft: Draft,
    /// The key the keypad's ring is on.
    key: PhysicalKey,
}

/// The rows of Global control, in order.
pub(crate) const GLOBAL_ROLES: [Role; 4] = [Role::Volume, Role::Source, Role::Power, Role::Voice];

/// What a key can be set to run when held, in the order the action screen offers them, and the domain a target's id begins
/// with, which says which of them it is.
const ACTIONS: [(TargetKind, &str); 3] = [(TargetKind::Script, "script"), (TargetKind::Button, "button"), (TargetKind::Scene, "scene")];

fn run_label(kind: TargetKind) -> &'static str {
    match kind {
        TargetKind::Script => i18n::tr("Run a script"),
        TargetKind::Button => i18n::tr("Press a button"),
        TargetKind::Scene => i18n::tr("Activate a scene"),
        _ => "",
    }
}

fn verb(kind: TargetKind) -> &'static str {
    match kind {
        TargetKind::Button => i18n::tr("Presses"),
        TargetKind::Scene => i18n::tr("Activates"),
        _ => i18n::tr("Runs"),
    }
}

fn kind_of(target: &str) -> TargetKind {
    let domain = target.split_once('.').map_or(target, |(domain, _)| domain);
    ACTIONS.iter().find(|(_, d)| *d == domain).map_or(TargetKind::Script, |(kind, _)| *kind)
}

/// The mark a new action wears until it is given another.
fn default_mark(kind: TargetKind) -> &'static marks::Mark {
    match kind {
        TargetKind::Button => &marks::CONTROLLER,
        TargetKind::Scene => &marks::TV,
        _ => marks::GENERIC,
    }
}

/// "Runs script.movie_night": what holding the key does, as the keypad's row says it.
fn runs(id: &str) -> String {
    match kind_of(id) {
        TargetKind::Button => i18n::trf("Presses {}", &[&id]),
        TargetKind::Scene => i18n::trf("Activates {}", &[&id]),
        _ => i18n::trf("Runs {}", &[&id]),
    }
}

/// The first screen's rows: Global control, Inputs, Manage integrations.
const ROOT_GLOBAL: usize = 0;
const ROOT_INPUTS: usize = 1;
const ROOT_MANAGE: usize = 2;
fn key_actions() -> &'static str {
    i18n::tr("Key actions")
}
fn key_count(count: usize) -> String {
    if count == 0 { no_inputs_shown().to_string() } else { count.to_string() }
}
fn key_actions_detail(host: &Host) -> String {
    match (host.modules().global.holds.len(), actions_driver(host)) {
        (0, Some(driver)) => i18n::trf("Hold a key to run {}", &[&name_of(host, &driver)]),
        (0, None) => i18n::tr("Hold a key to run an action").to_string(),
        (1, _) => i18n::tr("1 key runs an action").to_string(),
        (n, _) => i18n::trf("{} keys run an action", &[&n]),
    }
}
fn manage_row() -> &'static str {
    i18n::tr("Manage integrations")
}
fn delete_input() -> &'static str {
    i18n::tr("Delete input")
}
fn waiting_row() -> &'static str {
    i18n::tr("Waiting for the source's inputs")
}
fn no_inputs_shown() -> &'static str {
    i18n::tr("None")
}
fn icon_row() -> &'static str {
    i18n::tr("Icon")
}
fn colour_row() -> &'static str {
    i18n::tr("Colour")
}
/// A grid picker's first tile, and the value of its row: the input keeps the mark or colour it would have anyway.
fn automatic() -> &'static str {
    i18n::tr("Automatic")
}
/// Manage integrations lists one row per driver, then Add and the web row.
fn add_row() -> &'static str {
    i18n::tr("Add integration")
}
fn web_row() -> &'static str {
    i18n::tr("Set up from a computer")
}

/// A setup field's label in the current language: the drivers keep theirs as constants in English.
fn field_label(f: &Field) -> &'static str {
    match f.label {
        "Host" => i18n::tr("Host"),
        "Address" => i18n::tr("Address"),
        "WebSocket port" => i18n::tr("WebSocket port"),
        "Web server port" => i18n::tr("Web server port"),
        "Username" => i18n::tr("Username"),
        "Self-signed" => i18n::tr("Self-signed"),
        "Port" => i18n::tr("Port"),
        "Password" => i18n::tr("Password"),
        "Key" => i18n::tr("Key"),
        "Credential" => i18n::tr("Credential"),
        "Certificate" => i18n::tr("Certificate"),
        "Allow self-signed certificate" => i18n::tr("Allow self-signed certificate"),
        "Access token" => i18n::tr("Access token"),
        other => other,
    }
}

fn row(label: impl Into<String>) -> Row {
    Row { label: label.into(), ..Default::default() }
}

pub(crate) fn spec_of(host: &Host, driver: &str) -> Option<&'static Spec> {
    host.registry().spec(&host.modules().drivers.get(driver)?.kind)
}

/// Sets one of a driver's fields as its spec types it; a key its spec doesn't have is left alone.
pub(crate) fn set_field(m: &mut Modules, host: &Host, driver: &str, key: &str, value: &str) {
    let spec = m.drivers.get(driver).and_then(|d| host.registry().spec(&d.kind));
    if let Some(field) = spec.and_then(|s| s.field(key)) {
        m.set_field(driver, field, value);
    }
}

fn icon_of(host: &Host, driver: &str) -> &'static str {
    spec_of(host, driver).map_or("", |s| s.icon)
}

pub(crate) fn name_of(host: &Host, driver: &str) -> String {
    spec_of(host, driver).map_or_else(|| driver.to_string(), |s| s.name.to_string())
}

/// The integrations not set up yet; one instance per type.
pub(crate) fn addable(host: &Host) -> impl Iterator<Item = &'static Spec> + '_ {
    host.registry().specs().filter(move |s| !host.modules().drivers.values().any(|d| d.kind == s.id))
}

/// The drivers that can fill an input's slot.
pub(crate) fn slot_drivers(host: &Host, slot: Slot) -> Vec<String> {
    host.modules()
        .drivers
        .keys()
        .filter(|id| spec_of(host, id).is_some_and(|s| if slot == Slot::Remote { s.provides.remote } else { s.provides.ui }))
        .cloned()
        .collect()
}

/// What a global role is bound to: voice to a pipeline, the rest to a media player.
pub(crate) fn role_kind(role: Role) -> TargetKind {
    if role == Role::Voice { TargetKind::Pipeline } else { TargetKind::MediaPlayer }
}

/// The driver that can be global control. Home Assistant is the only one so far; one instance per type.
pub(crate) fn global_driver(host: &Host) -> Option<String> {
    host.modules().drivers.keys().find(|id| spec_of(host, id).is_some_and(|s| s.provides.global)).cloned()
}

/// The driver that lists the scripts, buttons and scenes a key can run. One instance per type.
pub(crate) fn actions_driver(host: &Host) -> Option<String> {
    host.modules().drivers.keys().find(|id| spec_of(host, id).is_some_and(|s| s.provides.actions)).cloned()
}

/// The drivers that can be global power without being global control.
pub(crate) fn power_providers(host: &Host) -> Vec<String> {
    host.modules().drivers.keys().filter(|id| spec_of(host, id).is_some_and(|s| s.provides.power && !s.provides.global)).cloned().collect()
}

/// What a binding points at, as a person would say it: the target's name as its driver last gave it, or the driver
/// itself.
fn bound_name(host: &Host, known: &KnownTargets, b: &Binding) -> String {
    if spec_of(host, &b.driver).is_some_and(|s| s.provides.global) { target_name(known, &b.driver, &b.target) } else { name_of(host, &b.driver) }
}

fn target_name(known: &KnownTargets, driver: &str, id: &str) -> String {
    known.name(driver, id).map_or_else(|| short(id), str::to_string)
}

fn input_of(host: &Host, id: &str) -> Option<Input> {
    host.inputs().into_iter().find(|i| i.id == id)
}

impl Integrations {
    /// Opens on the first screen.
    pub(crate) fn open(&mut self) {
        (self.stack, self.targets, self.saved, self.editing, self.phase) = (vec![(Screen::Root, 0)], None, None, None, Phase::default());
        self.key = PhysicalKey::Play;
    }

    /// Opens where an empty input list is fixed: the Add input screen when there is no Inputs device, the device's own
    /// screen while it has listed none, else the input list (every input is hidden).
    pub(crate) fn open_for_inputs(&mut self, host: &Host) {
        self.open();
        let m = host.modules();
        let inputs = vec![(Screen::Root, ROOT_INPUTS), (Screen::Inputs, 0)];
        self.stack = match &m.global.source {
            _ if !host.inputs().is_empty() => inputs,
            None => [inputs, vec![(Screen::AddInput, 0)]].concat(),
            Some(b) => {
                let at = m.drivers.keys().position(|id| *id == b.driver).unwrap_or(0);
                vec![(Screen::Root, ROOT_MANAGE), (Screen::Manage, at), (Screen::Driver(b.driver.clone()), 0)]
            }
        };
    }

    fn top(&self) -> &Screen {
        self.stack.last().map_or(&Screen::Root, |(s, _)| s)
    }

    fn push(&mut self, screen: Screen) {
        (self.targets, self.saved) = (None, None);
        self.stack.push((screen, 0));
    }

    pub(crate) fn with_known(known: KnownTargets) -> Self {
        Self { known, ..Self::default() }
    }

    pub(crate) fn known(&self) -> &KnownTargets {
        &self.known
    }

    /// A picker is fetching `driver`'s targets: meanwhile it shows the list from last time.
    pub(crate) fn loading(&mut self, driver: &str, kind: TargetKind) {
        if let Some(saved) = self.known.get(driver, kind) {
            (self.targets, self.saved) = (Some(saved.to_vec()), Some(driver.to_string()));
        }
    }

    /// What the driver answered. An empty answer keeps the list from last time on screen; a list is kept for next
    /// time. `true` when what is kept changed and should be saved.
    pub(crate) fn targets_loaded(&mut self, driver: &str, kind: TargetKind, targets: Vec<Target>) -> bool {
        if targets.is_empty() {
            self.targets.get_or_insert_with(Vec::new);
            return false;
        }
        (self.targets, self.saved) = (Some(targets.clone()), None);
        self.known.put(driver, kind, targets)
    }

    pub(crate) fn page(&self, host: &Host) -> Page {
        let m = host.modules();
        let focus = self.stack.last().map_or(0, |(_, f)| *f);
        let grid = self.grid(host);
        let (title, rows) = match self.top() {
            Screen::Root => {
                let rows = vec![
                    Row { chevron: true, ..row(i18n::tr("Global control")) },
                    Row { value: shown(host), chevron: true, ..row(i18n::tr("Inputs")) },
                    Row { glyph: RowGlyph::More, chevron: true, ..row(manage_row()) },
                ];
                (i18n::tr("Integrations").to_string(), rows)
            }
            Screen::Manage => {
                let statuses = host.statuses();
                let mut rows: Vec<Row> = m
                    .drivers
                    .iter()
                    .map(|(id, entry)| {
                        let status = statuses.iter().find(|(s, ..)| s == id).map(|(_, _, s)| s);
                        let dot = match status.map(|s| s.health) {
                            Some(Health::Up) => Dot::Up,
                            Some(Health::Down) => Dot::Down,
                            _ => Dot::Unknown,
                        };
                        let word = status.map_or_else(|| i18n::tr("Unknown type").to_string(), status_word);
                        let address = spec_of(host, id).and_then(|s| s.address).and_then(|key| entry.text(key));
                        let detail = address.map_or_else(|| word.clone(), |a| format!("{word} · {a}"));
                        Row { icon: icon_of(host, id), detail, chevron: true, dot, ..row(name_of(host, id)) }
                    })
                    .collect();
                if self.addable(host).next().is_some() {
                    rows.push(Row { glyph: RowGlyph::Add, chevron: true, ..row(add_row()) });
                }
                rows.push(Row { glyph: RowGlyph::Computer, chevron: true, detail: i18n::tr("From a browser on the same Wi-Fi").into(), ..row(web_row()) });
                (manage_row().to_string(), rows)
            }
            Screen::Global => {
                let target = |b: &Option<Binding>| b.as_ref().map_or(i18n::tr("None").to_string(), |b| bound_name(host, &self.known, b));
                let rows = vec![
                    Row { value: target(&m.global.volume), chevron: true, detail: i18n::tr("Volume and mute").into(), ..row(i18n::tr("Volume")) },
                    Row { value: target(&m.global.source), chevron: true, detail: i18n::tr("The input list").into(), ..row(i18n::tr("Inputs")) },
                    Row { value: target(&m.power_binding().cloned()), chevron: true, detail: i18n::tr("On and off").into(), ..row(i18n::tr("Power")) },
                    Row { value: target(&m.global.voice), chevron: true, detail: i18n::tr("Where the voice key sends speech").into(), ..row(i18n::tr("Voice")) },
                    Row { head: i18n::tr("Custom"), value: key_count(m.global.holds.len()), detail: key_actions_detail(host), chevron: true, ..row(key_actions()) },
                ];
                (i18n::tr("Global control").to_string(), rows)
            }
            Screen::PickRole(role) => {
                let bound = match role {
                    Role::Volume => &m.global.volume,
                    Role::Source => &m.global.source,
                    Role::Power => &m.power_binding().cloned(),
                    Role::Voice => &m.global.voice,
                };
                let title = match role {
                    Role::Volume => i18n::tr("Volume"),
                    Role::Source => i18n::tr("Inputs"),
                    Role::Power => i18n::tr("Power"),
                    Role::Voice => i18n::tr("Voice"),
                };
                let providers = if *role == Role::Power { power_providers(host) } else { Vec::new() };
                let on_provider = bound.as_ref().is_some_and(|b| providers.contains(&b.driver));
                let global = global_driver(host);
                let mut rows = match &global {
                    Some(d) => self.target_rows(d, bound.as_ref().filter(|_| !on_provider).map(|b| b.target.as_str()), Some(!on_provider && bound.is_none())),
                    None if providers.is_empty() => vec![row(i18n::tr("Add Home Assistant first"))],
                    None => vec![Row { checked: bound.is_none(), ..row(i18n::tr("None")) }],
                };
                rows.extend(providers.iter().map(|id| Row { icon: icon_of(host, id), checked: bound.as_ref().is_some_and(|b| b.driver == *id), ..row(name_of(host, id)) }));
                (self.offline_title(host, title, global.as_deref()), rows)
            }
            Screen::Keys => (key_actions().to_string(), vec![self.key_row(host, self.key)]),
            Screen::KeyAction(button) => (keypad::name(keypad::key_of(*button)).to_string(), self.key_action_rows(host, *button)),
            Screen::PickAction { key, kind } => {
                let driver = actions_driver(host);
                let current = m.global.holds.get(key).filter(|h| driver.as_deref() == Some(h.binding.driver.as_str())).map(|h| h.binding.target.as_str());
                let rows = match &driver {
                    Some(d) => self.target_rows(d, current, None),
                    None => vec![row(i18n::tr("Add Home Assistant first"))],
                };
                (self.offline_title(host, run_label(*kind), driver.as_deref()), rows)
            }
            Screen::Driver(id) => {
                let entry = &m.drivers[id];
                let spec = spec_of(host, id);
                let mut rows: Vec<Row> = spec
                    .into_iter()
                    .flat_map(|s| s.visible_fields())
                    .map(|f| {
                        if f.kind == FieldKind::Toggle {
                            return Row { value: if entry.flag(f.key) { i18n::tr("On") } else { i18n::tr("Off") }.into(), ..row(field_label(f)) };
                        }
                        let value = match (f.kind, entry.text(f.key)) {
                            (FieldKind::Secret, Some(_)) => i18n::tr("Set").to_string(),
                            (FieldKind::Secret, None) | (_, None) if f.required => i18n::tr("Not set").to_string(),
                            (_, None) => i18n::tr("None").to_string(),
                            (_, Some(v)) => v,
                        };
                        Row { value, chevron: true, ..row(field_label(f)) }
                    })
                    .collect();
                if spec.is_some_and(|s| s.pairing.is_some()) {
                    let needed = host.statuses().iter().any(|(d, _, s)| d == id && s.health == Health::NotPaired);
                    rows.push(Row { value: if needed { i18n::tr("Needed").into() } else { String::new() }, chevron: true, detail: i18n::tr("Type the code the device shows").into(), ..row(i18n::tr("Pair")) });
                }
                rows.push(row(i18n::trf("Remove {}", &[&name_of(host, id)])));
                (name_of(host, id), rows)
            }
            Screen::Pairing(id) => {
                let name = name_of(host, id);
                let rows = match &self.phase {
                    Phase::Starting => vec![row(i18n::trf("Contacting {}…", &[&name]))],
                    Phase::Waiting => vec![Row { detail: i18n::tr("Shown on the device").into(), chevron: true, ..row(i18n::tr("Enter the code")) }],
                    Phase::Checking => vec![row(i18n::tr("Checking the code…"))],
                    Phase::Failed(why) => vec![Row { detail: why.clone(), ..row(i18n::tr("Try again")) }],
                };
                (i18n::trf("Pair {}", &[&name]), rows)
            }
            Screen::PickField { driver, key } => {
                let label = spec_of(host, driver).and_then(|s| s.fields.iter().find(|f| f.key == *key)).map_or(*key, field_label);
                let current = m.drivers.get(driver).and_then(|d| d.text(key));
                (self.offline_title(host, label, Some(driver)), self.target_rows(driver, current.as_deref(), Some(current.is_none())))
            }
            Screen::Remove(id) => (i18n::trf("Remove {}?", &[&name_of(host, id)]), vec![row(i18n::trf("Remove {}", &[&name_of(host, id)])), row(i18n::tr("Cancel"))]),
            Screen::Add => {
                let rows = self
                    .addable(host)
                    .map(|s| {
                        let jobs: Vec<&str> =
                            [(s.provides.global, i18n::tr("volume, inputs and power")), (s.provides.remote, i18n::tr("buttons")), (s.provides.ui, i18n::tr("screen")), (s.provides.power && !s.provides.global, i18n::tr("power"))].into_iter().filter(|(y, _)| *y).map(|(_, j)| j).collect();
                        Row { icon: s.icon, detail: capitalise(&jobs.join(", ")), chevron: true, ..row(s.title()) }
                    })
                    .collect();
                (add_row().to_string(), rows)
            }
            Screen::Inputs => {
                let rows = host
                    .inputs()
                    .into_iter()
                    .map(|i| Row {
                        icon: host.icon(&i).unwrap_or(""),
                        detail: if i.hidden { i18n::tr("Hidden").into() } else { String::new() },
                        value: i.ui.as_deref().map(|d| name_of(host, d)).unwrap_or_default(),
                        chevron: true,
                        dot: if i.changed { Dot::Changed } else { Dot::None },
                        ..row(i.name)
                    })
                    .collect::<Vec<_>>();
                let rows = if waiting(host) { [vec![row(waiting_row())], rows].concat() } else { rows };
                let add = Row { glyph: RowGlyph::Add, chevron: true, ..row(add_input()) };
                (inputs_place().to_string(), [rows, vec![add]].concat())
            }
            Screen::Input(id) => match input_of(host, id) {
                Some(i) => {
                    let slot = |d: &Option<String>| d.as_deref().map_or(i18n::tr("Nothing").to_string(), |d| name_of(host, d));
                    let renamed = !i.custom && i.name != i.id;
                    let mut rows = vec![
                        Row { value: i.name.clone(), chevron: true, dot: if renamed { Dot::Changed } else { Dot::None }, ..row(i18n::tr("Name")) },
                        Row { icon: i.icon.as_deref().and_then(marks::by_id).map_or_else(|| own_mark(host, &i), |m| m.path), value: i.icon.as_deref().and_then(marks::by_id).map_or(automatic(), |m| m.label()).into(), chevron: true, ..row(icon_row()) },
                        Row { value: i.colour.as_deref().and_then(swatch::by_id).map_or(automatic(), |s| s.name()).into(), chevron: true, ..row(colour_row()) },
                        Row { checked: !i.hidden, ..row(i18n::tr("Show in the list")) },
                        row(i18n::tr("Move up")),
                        row(i18n::tr("Move down")),
                        Row { value: slot(&i.remote), chevron: true, detail: i18n::tr("Where the buttons go").into(), ..row(i18n::tr("Remote")) },
                        Row { value: slot(&i.ui), chevron: true, detail: i18n::tr("What the screen shows").into(), ..row(i18n::tr("Screen")) },
                    ];
                    if i.custom {
                        rows.push(row(delete_input()));
                    } else if i.changed {
                        rows.push(Row { detail: i18n::tr("Its own name, shown, in its own place").into(), ..row(i18n::tr("Reset")) });
                    }
                    (i.name, rows)
                }
                None => (id.clone(), vec![row(i18n::tr("The source no longer lists it"))]),
            },
            Screen::AddInput => {
                let slot = |d: &Option<String>| d.as_deref().map_or(i18n::tr("Nothing").to_string(), |d| name_of(host, d));
                let name = &self.draft.name;
                let rows = vec![
                    Row { value: if name.is_empty() { i18n::tr("Not set").into() } else { name.clone() }, chevron: true, ..row(i18n::tr("Name")) },
                    Row { value: slot(&self.draft.remote), chevron: true, detail: i18n::tr("Where the buttons go").into(), ..row(i18n::tr("Remote")) },
                    Row { value: slot(&self.draft.ui), chevron: true, detail: i18n::tr("What the screen shows").into(), ..row(i18n::tr("Screen")) },
                    Row { glyph: RowGlyph::Add, detail: if name.is_empty() { i18n::tr("Give it a name first").into() } else { String::new() }, ..row(add_input()) },
                ];
                (add_input().to_string(), rows)
            }
            Screen::DeleteInput(id) => {
                let name = input_of(host, id).map_or_else(|| id.clone(), |i| i.name);
                (i18n::trf("Delete {}?", &[&name]), vec![row(delete_input()), row(i18n::tr("Cancel"))])
            }
            Screen::PickIcon(_) => (icon_row().to_string(), Vec::new()),
            Screen::PickColour(_) => (colour_row().to_string(), Vec::new()),
            Screen::PickSlot { input, slot } => {
                let current = match input {
                    Slotted::Input(id) => input_of(host, id).and_then(|i| if *slot == Slot::Remote { i.remote } else { i.ui }),
                    Slotted::New => if *slot == Slot::Remote { self.draft.remote.clone() } else { self.draft.ui.clone() },
                };
                let mut rows = vec![Row { checked: current.is_none(), ..row(i18n::tr("Nothing")) }];
                for id in self.slot_drivers(host, *slot) {
                    rows.push(Row { icon: icon_of(host, &id), checked: current.as_deref() == Some(id.as_str()), ..row(name_of(host, &id)) });
                }
                (if *slot == Slot::Remote { i18n::tr("Remote") } else { i18n::tr("Screen") }.to_string(), rows)
            }
        };
        let focus = focus.min(rows.len().max(grid.len()).saturating_sub(1));
        let note = match self.top() {
            Screen::KeyAction(b) if keypad::repeats(*b) && !m.global.holds.contains_key(b) => {
                i18n::trf("Holding {} keeps changing channel. An action takes that hold; a tap still does what it always did.", &[&keypad::name(keypad::key_of(*b)).to_lowercase()])
            }
            _ => String::new(),
        };
        Page { title, rows, note, reset: matches!(self.top(), Screen::Global), keypad: self.keypad(host), grid, focus, depth: self.stack.len() }
    }

    /// The keypad, while it or an action screen over it is open.
    fn keypad(&self, host: &Host) -> Option<Keypad> {
        let sheet = match self.top() {
            Screen::Keys => false,
            Screen::KeyAction(_) | Screen::PickAction { .. } | Screen::PickIcon(Marked::Hold(_)) => true,
            _ => return None,
        };
        let name = keypad::name(self.key);
        Some(Keypad {
            focused: self.key,
            markers: self.markers(host),
            sheet,
            title: key_actions().into(),
            value: name.into(),
            caption: i18n::trf("Hold {}", &[&name.to_lowercase()]),
            row: self.key_row(host, self.key),
        })
    }

    /// What every key that has something to say wears: its action, or a lock.
    fn markers(&self, host: &Host) -> Vec<Marker> {
        let holds = &host.modules().global.holds;
        keypad::KEYS
            .into_iter()
            .filter_map(|key| match keypad::settable(key) {
                None => Some(Marker { key, badge: KeyBadge::Locked, mark: "" }),
                Some(b) => {
                    let hold = holds.get(&b)?;
                    Some(Marker { key, badge: if keypad::repeats(b) { KeyBadge::Replaces } else { KeyBadge::Action }, mark: marks::by_id(&hold.mark).map_or(marks::GENERIC.path, |m| m.path) })
                }
            })
            .collect()
    }

    /// The row under the keypad: what holding `key` does, or why it does nothing.
    fn key_row(&self, host: &Host, key: PhysicalKey) -> Row {
        let Some(button) = keypad::settable(key) else {
            return Row { glyph: RowGlyph::Lock, detail: keypad::lock_reason(key).into(), ..row(i18n::tr("Locked")) };
        };
        match host.modules().global.holds.get(&button) {
            Some(h) => {
                let replaces = keypad::repeats(button);
                let detail = if replaces { i18n::tr("Replaces: holding keeps changing channel").to_string() } else { runs(&h.binding.target) };
                Row { icon: marks::by_id(&h.mark).map_or(marks::GENERIC.path, |m| m.path), detail, warn: replaces, chevron: true, ..row(h.name.clone()) }
            }
            None => Row { detail: i18n::tr("OK to set one").into(), chevron: true, ..row(i18n::tr("No action")) },
        }
    }

    fn key_action_rows(&self, host: &Host, button: Button) -> Vec<Row> {
        let m = host.modules();
        match m.global.holds.get(&button) {
            Some(h) => {
                let target = self.known.name(&h.binding.driver, &h.binding.target).map_or_else(|| h.name.clone(), str::to_string);
                let mark = marks::by_id(&h.mark);
                vec![
                    Row { value: target, detail: h.binding.target.clone(), chevron: true, ..row(verb(kind_of(&h.binding.target))) },
                    Row { value: h.name.clone(), chevron: true, ..row(name_caption()) },
                    Row { icon: mark.map_or(marks::GENERIC.path, |m| m.path), value: mark.map_or("", |m| m.label()).into(), chevron: true, ..row(icon_row()) },
                    Row { danger: true, ..row(i18n::tr("Remove")) },
                ]
            }
            None if actions_driver(host).is_none() => vec![row(i18n::tr("Add Home Assistant first"))],
            None => ACTIONS.iter().enumerate().map(|(i, (kind, _))| Row { head: if i == 0 { i18n::tr("When held") } else { "" }, chevron: true, ..row(run_label(*kind)) }).collect(),
        }
    }

    /// The tiles of the open picker, when it is a grid: Automatic first, then every mark by section, or every colour.
    fn grid(&self, host: &Host) -> Vec<GridItem> {
        match self.top() {
            Screen::PickIcon(Marked::Hold(button)) => {
                let current = host.modules().global.holds.get(button).map(|h| h.mark.as_str());
                let marks = marks::SECTIONS.iter().flat_map(|s| s.marks.iter().map(move |m| (s.label(), m)));
                marks.map(|(section, m)| GridItem { section, name: m.label(), mark: m.path, checked: current == Some(m.id), ..Default::default() }).collect()
            }
            Screen::PickIcon(Marked::Input(id)) => {
                let Some(input) = input_of(host, id) else { return Vec::new() };
                let auto = GridItem { name: automatic(), mark: own_mark(host, &input), checked: input.icon.is_none(), ..Default::default() };
                let marks = marks::SECTIONS.iter().flat_map(|s| s.marks.iter().map(move |m| (s.label(), m)));
                let marks = marks.map(|(section, m)| GridItem { section, name: m.label(), mark: m.path, checked: input.icon.as_deref() == Some(m.id), ..Default::default() });
                std::iter::once(auto).chain(marks).collect()
            }
            Screen::PickColour(id) => {
                let current = input_of(host, id).and_then(|i| i.colour);
                let auto = GridItem { name: automatic(), mark: marks::GENERIC.path, checked: current.is_none(), ..Default::default() };
                let colours = SWATCHES.iter().map(|s| GridItem { name: s.name(), colour: Some(s.rgb), checked: current.as_deref() == Some(s.id), ..Default::default() });
                std::iter::once(auto).chain(colours).collect()
            }
            _ => Vec::new(),
        }
    }

    /// Opens a grid picker on the tile that is ticked.
    fn push_grid(&mut self, screen: Screen, host: &Host) {
        self.push(screen);
        let ticked = self.grid(host).iter().position(|t| t.checked).unwrap_or(0);
        if let Some((_, focus)) = self.stack.last_mut() {
            *focus = ticked;
        }
    }

    /// "None" (ticked when `none_checked`), then what the picker offers, the current one ticked.
    /// A picker's title, marked when it shows the list from last time because its driver is not connected.
    fn offline_title(&self, host: &Host, title: &str, driver: Option<&str>) -> String {
        let up = |d: &str| host.statuses().iter().any(|(id, _, s)| id == d && s.health == Health::Up);
        match driver {
            Some(d) if self.saved.as_deref() == Some(d) && !up(d) => i18n::trf("{} · offline", &[&title]),
            _ => title.to_string(),
        }
    }

    /// With nothing to list, what is bound still shows, by the name its driver last gave it.
    fn target_rows(&self, driver: &str, current: Option<&str>, none_checked: Option<bool>) -> Vec<Row> {
        let mut rows: Vec<Row> = none_checked.map(|checked| Row { checked, ..row(i18n::tr("None")) }).into_iter().collect();
        let bound = current.map(|id| Row { checked: true, detail: id.to_string(), ..row(target_name(&self.known, driver, id)) });
        match &self.targets {
            None => rows.push(bound.unwrap_or_else(|| row(i18n::tr("Loading…")))),
            Some(t) if t.is_empty() => rows.push(bound.unwrap_or_else(|| row(i18n::tr("Nothing found")))),
            Some(t) => rows.extend(t.iter().map(|t| Row { detail: t.id.clone(), checked: current == Some(t.id.as_str()), ..row(t.name.clone()) })),
        }
        rows
    }

    fn addable<'a>(&self, host: &'a Host) -> impl Iterator<Item = &'static Spec> + 'a {
        addable(host)
    }

    fn slot_drivers(&self, host: &Host, slot: Slot) -> Vec<String> {
        slot_drivers(host, slot)
    }

    /// The target a picker row stands for: `None` for the first row, the row's target after; nothing while loading.
    fn picked_target(&self, row: usize) -> Option<Option<String>> {
        match row {
            0 => Some(None),
            n => self.targets.as_ref()?.get(n - 1).map(|t| Some(t.id.clone())),
        }
    }

    pub(crate) fn pick(&mut self, at: usize, host: &Host) -> Effect {
        if let Some((_, focus)) = self.stack.last_mut() {
            *focus = at;
        }
        let mut m = host.modules().clone();
        match self.top().clone() {
            Screen::Root => {
                match at {
                    ROOT_GLOBAL => self.push(Screen::Global),
                    ROOT_INPUTS => self.push(Screen::Inputs),
                    _ => self.push(Screen::Manage),
                }
                Effect::Stay
            }
            Screen::Manage => {
                let drivers: Vec<String> = host.modules().drivers.keys().cloned().collect();
                match at {
                    n if n < drivers.len() => self.push(Screen::Driver(drivers[n].clone())),
                    n if n == drivers.len() && self.addable(host).next().is_some() => self.push(Screen::Add),
                    _ => return Effect::OpenConfigurator,
                }
                Effect::Stay
            }
            Screen::Global if at >= GLOBAL_ROLES.len() => {
                self.push(Screen::Keys);
                Effect::Stay
            }
            Screen::Global => {
                let role = GLOBAL_ROLES[at];
                self.push(Screen::PickRole(role));
                let kind = role_kind(role);
                match global_driver(host) {
                    Some(driver) => Effect::Load { driver, kind },
                    None => Effect::Stay,
                }
            }
            Screen::PickRole(role) => {
                let rows_before_providers = if global_driver(host).is_some() { self.targets.as_ref().map_or(1, |t| t.len().max(1)) } else { 0 };
                let provider = at.checked_sub(rows_before_providers + 1).and_then(|i| power_providers(host).get(i).cloned()).filter(|_| role == Role::Power);
                let binding = match (at, provider) {
                    (0, _) => None,
                    (_, Some(driver)) => Some(Binding { target: driver.clone(), driver }),
                    _ => {
                        let (Some(driver), Some(Some(target))) = (global_driver(host), self.picked_target(at)) else { return Effect::Stay };
                        Some(Binding { driver, target })
                    }
                };
                m.bind(role, binding);
                self.pop();
                Effect::Apply(m)
            }
            Screen::Keys => {
                if let Some(button) = keypad::settable(self.key) {
                    self.push(Screen::KeyAction(button));
                }
                Effect::Stay
            }
            Screen::KeyAction(button) => match m.global.holds.get(&button).cloned() {
                Some(hold) => match at {
                    0 => {
                        let (driver, kind) = (hold.binding.driver, kind_of(&hold.binding.target));
                        self.push(Screen::PickAction { key: button, kind });
                        Effect::Load { driver, kind }
                    }
                    1 => {
                        self.editing = Some(Editing::Hold(button));
                        Effect::Text { title: keypad::name(keypad::key_of(button)).into(), caption: name_caption().into(), text: hold.name, kind: InputKind::Text }
                    }
                    2 => {
                        self.push_grid(Screen::PickIcon(Marked::Hold(button)), host);
                        Effect::Stay
                    }
                    _ => {
                        m.remove_hold(button);
                        self.pop();
                        Effect::Apply(m)
                    }
                },
                None => match (ACTIONS.get(at), actions_driver(host)) {
                    (Some(&(kind, _)), Some(driver)) => {
                        self.push(Screen::PickAction { key: button, kind });
                        Effect::Load { driver, kind }
                    }
                    _ => Effect::Stay,
                },
            },
            Screen::PickAction { key, kind } => {
                let (Some(driver), Some(target)) = (actions_driver(host), self.targets.as_ref().and_then(|t| t.get(at)).cloned()) else { return Effect::Stay };
                let binding = Binding { driver, target: target.id };
                let action = match m.global.holds.get(&key) {
                    Some(hold) => HoldAction { binding, ..hold.clone() },
                    None => HoldAction { binding, name: target.name, mark: default_mark(kind).id.into() },
                };
                m.set_hold(key, action);
                self.pop();
                Effect::Apply(m)
            }
            Screen::Driver(id) => {
                let spec = spec_of(host, &id);
                let fields: Vec<&Field> = spec.into_iter().flat_map(|s| s.visible_fields()).collect();
                if spec.is_some_and(|s| s.pairing.is_some()) && at == fields.len() {
                    return self.start_pairing(id, None);
                }
                match fields.get(at).copied() {
                    Some(f) => match f.kind {
                        FieldKind::Toggle => {
                            let on = m.drivers.get(&id).is_some_and(|d| d.flag(f.key));
                            m.set_flag(&id, f, !on);
                            Effect::Apply(m)
                        }
                        FieldKind::Target(kind) => {
                            self.push(Screen::PickField { driver: id.clone(), key: f.key });
                            Effect::Load { driver: id, kind }
                        }
                        kind => {
                            let current = m.drivers.get(&id).and_then(|d| d.text(f.key)).filter(|_| kind != FieldKind::Secret).unwrap_or_default();
                            self.editing = Some(Editing::Field { driver: id.clone(), key: f.key });
                            Effect::Text { title: name_of(host, &id), caption: field_label(f).to_string(), text: current, kind: input_kind(kind) }
                        }
                    },
                    None => {
                        self.push(Screen::Remove(id));
                        Effect::Stay
                    }
                }
            }
            Screen::PickField { driver, key } => {
                let Some(target) = self.picked_target(at) else { return Effect::Stay };
                set_field(&mut m, host, &driver, key, target.as_deref().unwrap_or(""));
                self.pop();
                Effect::Apply(m)
            }
            Screen::Remove(id) => {
                if at == 0 {
                    m.remove_driver(&id);
                    self.pop();
                    self.pop();
                    return Effect::Apply(m);
                }
                self.pop();
                Effect::Stay
            }
            Screen::Add => {
                let Some(spec) = self.addable(host).nth(at) else { return Effect::Stay };
                let id = m.add_driver(spec.id, host.registry().defaults(spec.id));
                self.pop();
                self.push(Screen::Driver(id));
                Effect::Apply(m)
            }
            Screen::Inputs => {
                let all = host.inputs();
                let waiting = usize::from(waiting(host));
                match at.checked_sub(waiting).and_then(|i| all.get(i)) {
                    Some(i) => self.push(Screen::Input(i.id.clone())),
                    None if at == waiting + all.len() => {
                        self.draft = Draft::default();
                        self.push(Screen::AddInput);
                    }
                    None => {}
                }
                Effect::Stay
            }
            Screen::AddInput => match at {
                0 => self.ask_new_name(),
                1 | 2 => {
                    self.push(Screen::PickSlot { input: Slotted::New, slot: if at == 1 { Slot::Remote } else { Slot::Ui } });
                    Effect::Stay
                }
                _ if self.draft.name.trim().is_empty() => self.ask_new_name(),
                _ => {
                    let Draft { name, remote, ui } = std::mem::take(&mut self.draft);
                    m.add_input(&name, remote, ui);
                    self.pop();
                    // It joins the list last, so that is where the list behind keeps its focus.
                    if let Some((_, focus)) = self.stack.last_mut() {
                        *focus = host.inputs().len();
                    }
                    Effect::Apply(m)
                }
            },
            Screen::DeleteInput(id) => {
                if at == 0 {
                    m.remove_input(&id);
                    self.pop();
                    self.pop();
                    return Effect::Apply(m);
                }
                self.pop();
                Effect::Stay
            }
            Screen::Input(id) => {
                let Some(input) = input_of(host, &id) else { return Effect::Stay };
                let order: Vec<String> = host.inputs().into_iter().map(|i| i.id).collect();
                match at {
                    0 => {
                        self.editing = Some(Editing::Name(id.clone()));
                        let title = if input.custom { input.name.clone() } else { input.id.clone() };
                        return Effect::Text { title, caption: name_caption().into(), text: input.name, kind: InputKind::Text };
                    }
                    1 => {
                        self.push_grid(Screen::PickIcon(Marked::Input(id)), host);
                        return Effect::Stay;
                    }
                    2 => {
                        self.push_grid(Screen::PickColour(id), host);
                        return Effect::Stay;
                    }
                    3 => m.set_hidden(&id, !input.hidden),
                    4 | 5 => {
                        let by = if at == 4 { -1 } else { 1 };
                        m.move_input(&order, &id, by);
                        // The list behind keeps its focus on the input that moved.
                        if let Some(at) = order.iter().position(|i| *i == id) {
                            let to = (at as isize + by).clamp(0, order.len() as isize - 1) as usize;
                            if let Some((_, focus)) = self.stack.iter_mut().rev().nth(1) {
                                *focus = to;
                            }
                        }
                    }
                    6 => {
                        self.push(Screen::PickSlot { input: Slotted::Input(id), slot: Slot::Remote });
                        return Effect::Stay;
                    }
                    7 => {
                        self.push(Screen::PickSlot { input: Slotted::Input(id), slot: Slot::Ui });
                        return Effect::Stay;
                    }
                    _ if input.custom => {
                        self.push(Screen::DeleteInput(id));
                        return Effect::Stay;
                    }
                    _ => m.reset_input(&id),
                }
                Effect::Apply(m)
            }
            Screen::PickIcon(Marked::Input(id)) => {
                // The first tile is Automatic: no mark of its own.
                m.set_icon(&id, at.checked_sub(1).and_then(|i| marks::all().nth(i)).map(|mark| mark.id.to_string()));
                self.pop();
                Effect::Apply(m)
            }
            Screen::PickIcon(Marked::Hold(button)) => {
                if let (Some(hold), Some(mark)) = (m.global.holds.get(&button).cloned(), marks::all().nth(at)) {
                    m.set_hold(button, HoldAction { mark: mark.id.into(), ..hold });
                }
                self.pop();
                Effect::Apply(m)
            }
            Screen::PickColour(id) => {
                m.set_colour(&id, at.checked_sub(1).and_then(|i| SWATCHES.get(i)).map(|s| s.id.to_string()));
                self.pop();
                Effect::Apply(m)
            }
            Screen::Pairing(id) => match self.phase.clone() {
                Phase::Waiting => self.ask_code(&id, host, code_caption()),
                Phase::Failed(_) => self.start_pairing(id, None),
                Phase::Starting | Phase::Checking => Effect::Stay,
            },
            Screen::PickSlot { input, slot } => {
                let driver = match at {
                    0 => None,
                    n => match self.slot_drivers(host, slot).get(n - 1) {
                        Some(d) => Some(d.clone()),
                        None => return Effect::Stay,
                    },
                };
                self.pop();
                match input {
                    Slotted::Input(id) => {
                        m.set_slot(&id, slot, driver);
                        Effect::Apply(m)
                    }
                    Slotted::New => {
                        *if slot == Slot::Remote { &mut self.draft.remote } else { &mut self.draft.ui } = driver;
                        Effect::Stay
                    }
                }
            }
        }
    }

    /// The keyboard's Done. A pairable driver whose setup is complete, with nothing paired yet, goes on to pairing.
    pub(crate) fn text_entered(&mut self, text: &str, host: &Host) -> Effect {
        let mut m = host.modules().clone();
        match self.editing.take() {
            None => return Effect::Stay,
            Some(Editing::Code) => {
                self.phase = Phase::Checking;
                return Effect::Finish { code: text.trim().to_string() };
            }
            Some(Editing::Name(input)) => m.rename(&input, text),
            Some(Editing::Hold(button)) => match (text.trim(), m.global.holds.get(&button).cloned()) {
                ("", _) | (_, None) => return Effect::Stay,
                (name, Some(hold)) => {
                    m.set_hold(button, HoldAction { name: name.into(), ..hold });
                }
            },
            Some(Editing::NewName) => {
                self.draft.name = text.trim().to_string();
                return Effect::Stay;
            }
            Some(Editing::Field { driver, key }) => {
                set_field(&mut m, host, &driver, key, text);
                if needs_pairing(&m, &driver, host) {
                    return self.start_pairing(driver, Some(m));
                }
            }
        }
        Effect::Apply(m)
    }

    fn ask_new_name(&mut self) -> Effect {
        self.editing = Some(Editing::NewName);
        Effect::Text { title: add_input().into(), caption: name_caption().into(), text: self.draft.name.clone(), kind: InputKind::Text }
    }

    fn start_pairing(&mut self, driver: String, apply: Option<Modules>) -> Effect {
        if self.stack.last().is_none_or(|(s, _)| !matches!(s, Screen::Pairing(_))) {
            self.push(Screen::Pairing(driver.clone()));
        }
        self.phase = Phase::Starting;
        Effect::Pair { driver, apply }
    }

    /// The device answered and shows its code, or it did not.
    pub(crate) fn pair_started(&mut self, started: Result<(), PairError>, host: &Host) -> Effect {
        let Screen::Pairing(driver) = self.top().clone() else { return Effect::Stay };
        match started {
            Ok(()) => self.ask_code(&driver, host, code_caption()),
            Err(e) => {
                self.phase = Phase::Failed(pair_failure(e));
                Effect::Stay
            }
        }
    }

    /// The pairing's verdict on the code: done, mistyped (the keyboard again), or failed.
    pub(crate) fn pair_checked(&mut self, result: Result<Paired, PairError>, host: &Host) -> Effect {
        let Screen::Pairing(driver) = self.top().clone() else { return Effect::Stay };
        match result {
            Ok(fields) => {
                let mut m = host.modules().clone();
                for (key, value) in fields {
                    set_field(&mut m, host, &driver, key, &value);
                }
                self.pop();
                Effect::Apply(m)
            }
            Err(PairError::WrongCode) => self.ask_code(&driver, host, code_wrong()),
            Err(e) => {
                self.phase = Phase::Failed(pair_failure(e));
                Effect::Stay
            }
        }
    }

    fn ask_code(&mut self, driver: &str, host: &Host, caption: &str) -> Effect {
        let Some(pairing) = spec_of(host, driver).and_then(|s| s.pairing) else { return Effect::Stay };
        self.phase = Phase::Waiting;
        self.editing = Some(Editing::Code);
        Effect::Code { title: code_title().into(), caption: caption.into(), len: pairing.code_len }
    }

    fn pop(&mut self) {
        (self.targets, self.saved) = (None, None);
        self.stack.pop();
    }

    /// The header's button was held to its end: no role is bound and no key has an action.
    pub(crate) fn reset(&mut self, host: &Host) -> Effect {
        let mut m = host.modules().clone();
        m.reset_global();
        Effect::Apply(m)
    }

    /// The d-pad on the keypad: the ring goes to the nearest key that way.
    pub(crate) fn step(&mut self, dir: NavKey, places: &[Place]) {
        if let (Screen::Keys, Some(key)) = (self.top(), keypad::nearest(self.key, dir, places)) {
            self.key = key;
        }
    }

    /// A press of a key on the keypad takes the ring to it, if the remote has it.
    pub(crate) fn jump(&mut self, key: PhysicalKey, places: &[Place]) {
        if *self.top() == Screen::Keys && places.iter().any(|p| p.key == key) {
            self.key = key;
        }
    }

    /// A touch on a key: the ring goes to it, and a touch on the key it is on opens it.
    pub(crate) fn tap_key(&mut self, key: PhysicalKey, host: &Host) -> Effect {
        if *self.top() != Screen::Keys {
            return Effect::Stay;
        }
        if key == self.key {
            return self.pick(0, host);
        }
        self.key = key;
        Effect::Stay
    }

    /// One screen back; `Leave` from the first.
    pub(crate) fn back(&mut self) -> Effect {
        self.pop();
        if self.stack.is_empty() { Effect::Leave } else { Effect::Stay }
    }
}

/// Whether `driver` can be paired, has all it needs to be, and has nothing paired yet.
fn needs_pairing(m: &Modules, driver: &str, host: &Host) -> bool {
    let (Some(entry), Some(spec)) = (m.drivers.get(driver), spec_of(host, driver)) else { return false };
    let has = |f: &Field| entry.text(f.key).is_some();
    spec.pairing.is_some() && spec.fields.iter().filter(|f| f.required).all(has) && spec.fields.iter().filter(|f| f.kind == FieldKind::Credential).all(|f| !has(f))
}

fn pair_failure(e: PairError) -> String {
    match e {
        PairError::WrongCode => i18n::tr("Wrong code").into(),
        PairError::Failed(why) => why,
    }
}

/// The Inputs row of the first screen: how many are shown.
fn shown(host: &Host) -> String {
    match host.inputs().iter().filter(|i| !i.hidden).count() {
        0 => no_inputs_shown().to_string(),
        n => i18n::trf("{} shown", &[&n]),
    }
}

/// An Inputs device is set up and has listed none yet.
fn waiting(host: &Host) -> bool {
    host.modules().global.source.is_some() && host.inputs().is_empty()
}

/// An entity id without its domain: `media_player.receiver` → `receiver`.
pub(crate) fn short(target: &str) -> String {
    target.split_once('.').map_or(target, |(_, name)| name).to_string()
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use r3cui_sdk::api::Sources;
    use r3cui_sdk::api::PairError;
    use crate::host::testing::{Fakes, FAKE_PAIRABLE, FAKE_PAIRABLE_CREDENTIAL};

    fn setup() -> (Host, Fakes, Integrations) {
        let fakes = Fakes::default();
        let mut m = Modules::default();
        m.add_driver("fake-global", Default::default());
        m.bind(Role::Source, Some(Binding { driver: "fake-global".into(), target: "receiver".into() }));
        let host = Host::new(fakes.registry(), m);
        fakes.get("fake-global").set_sources(Sources { current: "TV".into(), list: vec!["TV".into(), "KODI".into()] });
        let mut ui = Integrations::default();
        ui.open();
        (host, fakes, ui)
    }

    fn labels(p: &Page) -> Vec<&str> {
        p.rows.iter().map(|r| r.label.as_str()).collect()
    }

    /// Picks the row labelled `label`, applying what it changes.
    fn tap(ui: &mut Integrations, host: &mut Host, label: &str) -> Effect {
        let at = ui.page(host).rows.iter().position(|r| r.label == label).unwrap_or_else(|| panic!("no {label:?} in {:?}", labels(&ui.page(host))));
        let effect = ui.pick(at, host);
        if let Effect::Apply(m) = &effect {
            host.apply(m.clone());
        }
        effect
    }

    /// Picks a grid picker's tile, applying what it changes.
    fn pick_tile(ui: &mut Integrations, host: &mut Host, at: usize) {
        let Effect::Apply(m) = ui.pick(at, host) else { panic!("picking tile {at} changed nothing") };
        host.apply(m);
    }

    /// The keyboard's Done, applying what it changes.
    fn type_text(ui: &mut Integrations, host: &mut Host, text: &str) -> Effect {
        let effect = ui.text_entered(text, host);
        if let Effect::Apply(m) = &effect {
            host.apply(m.clone());
        }
        effect
    }

    #[tokio::test]
    async fn adding_a_driver_and_putting_it_in_an_inputs_slots() {
        let (mut host, _fakes, mut ui) = setup();
        assert_eq!(labels(&ui.page(&host)), ["Global control", "Inputs", manage_row()]);
        assert!(ui.page(&host).rows[ROOT_MANAGE].value.is_empty());
        tap(&mut ui, &mut host, manage_row());
        assert_eq!(labels(&ui.page(&host)), ["Fake", add_row(), web_row()]);
        assert_eq!(tap(&mut ui, &mut host, web_row()), Effect::OpenConfigurator);
        tap(&mut ui, &mut host, add_row());
        assert!(matches!(tap(&mut ui, &mut host, "Fake"), Effect::Apply(_)));
        assert_eq!(labels(&ui.page(&host)), ["Host", "Remove Fake"], "straight into its setup");
        assert_eq!(ui.page(&host).rows[0].value, "Not set");
        let Effect::Text { title, text, .. } = tap(&mut ui, &mut host, "Host") else { panic!("asks for text") };
        assert_eq!((title.as_str(), text.as_str()), ("Fake", ""));
        type_text(&mut ui, &mut host, "theater.local");
        assert_eq!(ui.page(&host).rows[0].value, "theater.local");

        ui.back();
        let manage = ui.page(&host);
        assert_eq!(manage.rows[1].label, "Fake", "the new one is listed");
        assert_eq!(manage.rows[1].detail, "Connecting · theater.local", "its status, then its address");
        assert!(manage.rows[1].chevron && manage.rows[1].value.is_empty());
        ui.back();
        tap(&mut ui, &mut host, "Inputs");
        tap(&mut ui, &mut host, "KODI");
        tap(&mut ui, &mut host, "Screen");
        assert_eq!(labels(&ui.page(&host)), ["Nothing", "Fake"]);
        tap(&mut ui, &mut host, "Fake");
        assert_eq!(host.current("KODI").unwrap().ui.as_deref(), Some("fake-player"));
        assert_eq!(ui.page(&host).rows[7].value, "Fake", "back on the input, its screen slot filled");
        assert_eq!(ui.page(&host).focus, 7, "on the row it left from");
    }

    #[tokio::test]
    async fn inputs_are_renamed_hidden_moved_and_reset_with_a_mark() {
        let (mut host, _fakes, mut ui) = setup();
        tap(&mut ui, &mut host, "Inputs");
        assert_eq!(labels(&ui.page(&host)), ["TV", "KODI", add_input()]);
        tap(&mut ui, &mut host, "KODI");
        tap(&mut ui, &mut host, "Move up");
        tap(&mut ui, &mut host, "Show in the list");
        assert!(matches!(tap(&mut ui, &mut host, "Name"), Effect::Text { .. }));
        type_text(&mut ui, &mut host, "Kodi");
        assert_eq!(ui.page(&host).title, "Kodi");
        ui.back();
        let inputs = ui.page(&host);
        assert_eq!(labels(&inputs), ["Kodi", "TV", add_input()]);
        assert_eq!(inputs.focus, 0, "the focus followed it up");
        assert_eq!((inputs.rows[0].dot, inputs.rows[0].detail.as_str()), (Dot::Changed, "Hidden"));
        assert_eq!(inputs.rows[1].dot, Dot::Changed, "placed by the move too");
        tap(&mut ui, &mut host, "Kodi");
        tap(&mut ui, &mut host, "Reset");
        ui.back();
        assert_eq!(labels(&ui.page(&host)), ["TV", "KODI", add_input()]);
    }

    #[tokio::test]
    async fn global_control_is_picked_from_the_drivers_targets() {
        let (mut host, _fakes, mut ui) = setup();
        tap(&mut ui, &mut host, "Global control");
        let effect = tap(&mut ui, &mut host, "Volume");
        assert_eq!(effect, Effect::Load { driver: "fake-global".into(), kind: TargetKind::MediaPlayer });
        assert_eq!(labels(&ui.page(&host)), ["None", "Loading…"]);
        assert_eq!(ui.pick(1, &host), Effect::Stay, "nothing to pick while loading");
        ui.targets_loaded("fake-global", TargetKind::MediaPlayer, vec![Target { id: "media_player.amp".into(), name: "Amp".into() }]);
        tap(&mut ui, &mut host, "Amp");
        assert_eq!(host.modules().global.volume, Some(Binding { driver: "fake-global".into(), target: "media_player.amp".into() }));
        assert_eq!(ui.page(&host).rows[0].value, "Amp", "by the name its driver gave");
    }

    #[tokio::test]
    async fn pickers_show_what_is_bound_and_the_list_from_last_time_while_offline() {
        let (mut host, fakes, mut ui) = setup();
        let receiver = Target { id: "receiver".into(), name: "Receiver".into() };
        tap(&mut ui, &mut host, "Global control");
        tap(&mut ui, &mut host, "Inputs");
        let page = ui.page(&host);
        assert_eq!((labels(&page), page.rows[1].checked), (vec!["None", "receiver"], true), "bound, shown while loading");
        assert!(ui.targets_loaded("fake-global", TargetKind::MediaPlayer, vec![receiver.clone()]), "kept for next time");

        let mut ui = Integrations::with_known(ui.known().clone());
        ui.open();
        tap(&mut ui, &mut host, "Global control");
        assert_eq!(ui.page(&host).rows[1].value, "Receiver", "named as the driver last named it");
        fakes.get("fake-global").set_status(r3cui_sdk::api::Status::new(Health::Down));
        tap(&mut ui, &mut host, "Inputs");
        ui.loading("fake-global", TargetKind::MediaPlayer);
        assert!(!ui.targets_loaded("fake-global", TargetKind::MediaPlayer, Vec::new()), "nothing new to keep");
        let page = ui.page(&host);
        assert_eq!((page.title.as_str(), labels(&page)), ("Inputs · offline", vec!["None", "Receiver"]));
    }

    #[tokio::test]
    async fn an_empty_input_list_opens_where_it_is_fixed() {
        let fakes = Fakes::default();
        let mut m = Modules::default();
        m.add_driver("fake-global", Default::default());
        let mut host = Host::new(fakes.registry(), m.clone());
        let mut ui = Integrations::default();
        ui.open_for_inputs(&host);
        assert_eq!(ui.page(&host).title, add_input(), "no Inputs device and nothing made: where one is made");
        ui.back();
        assert_eq!(ui.page(&host).title, "Inputs");
        ui.back();
        assert_eq!(ui.page(&host).focus, ROOT_INPUTS);

        m.bind(Role::Source, Some(Binding { driver: "fake-global".into(), target: "receiver".into() }));
        host.apply(m.clone());
        ui.open_for_inputs(&host);
        assert_eq!(ui.page(&host).title, "Fake", "the source has listed nothing: its own screen");
        assert_eq!(ui.back(), Effect::Stay);
        assert_eq!(ui.page(&host).focus, 0, "back lands on its row in Manage");
        ui.back();
        assert_eq!(ui.page(&host).focus, ROOT_MANAGE, "and Manage on its row");

        fakes.get("fake-global").set_sources(Sources { current: "TV".into(), list: vec!["TV".into()] });
        m.set_hidden("TV", true);
        host.apply(m);
        ui.open_for_inputs(&host);
        assert_eq!(ui.page(&host).title, "Inputs", "all hidden: the input list");
    }

    fn without_a_source() -> (Host, Fakes, Integrations) {
        let fakes = Fakes::default();
        let mut m = Modules::default();
        m.add_driver("fake-player", Default::default());
        let host = Host::new(fakes.registry(), m);
        let mut ui = Integrations::default();
        ui.open();
        (host, fakes, ui)
    }

    #[tokio::test]
    async fn nothing_is_offered_until_an_input_is_made_by_hand() {
        let (mut host, _fakes, mut ui) = without_a_source();
        assert_eq!(ui.page(&host).rows[ROOT_INPUTS].value, "None");
        tap(&mut ui, &mut host, "Inputs");
        assert_eq!(labels(&ui.page(&host)), [add_input()], "no waiting row: nothing is waited for");

        tap(&mut ui, &mut host, add_input());
        let blank = ui.page(&host);
        assert_eq!((blank.title.as_str(), labels(&blank)), (add_input(), vec!["Name", "Remote", "Screen", add_input()]));
        assert_eq!((blank.rows[0].value.as_str(), blank.rows[1].value.as_str(), blank.rows[3].detail.as_str()), ("Not set", "Nothing", "Give it a name first"));
        assert!(matches!(tap(&mut ui, &mut host, add_input()), Effect::Text { .. }), "no name yet: asks for one");
        type_text(&mut ui, &mut host, "  Shield ");
        assert_eq!(ui.page(&host).rows[0].value, "Shield");
        tap(&mut ui, &mut host, "Remote");
        assert_eq!(labels(&ui.page(&host)), ["Nothing", "Fake"], "the same picker every input has");
        tap(&mut ui, &mut host, "Fake");
        assert_eq!(ui.page(&host).rows[1].value, "Fake", "back on the new input's page");
        assert!(host.inputs().is_empty(), "not made until asked");

        assert!(matches!(tap(&mut ui, &mut host, add_input()), Effect::Apply(_)));
        let list = ui.page(&host);
        assert_eq!((list.title.as_str(), labels(&list), list.focus), ("Inputs", vec!["Shield", add_input()], 0)); // focus: on the new input
        let own = host.inputs();
        assert_eq!((own.len(), own[0].custom, own[0].remote.as_deref(), own[0].ui.as_deref()), (1, true, Some("fake-player"), None));
        ui.back();
        assert_eq!(ui.page(&host).rows[ROOT_INPUTS].value, "1 shown");
        tap(&mut ui, &mut host, "Inputs");
        tap(&mut ui, &mut host, add_input());
        assert_eq!(ui.page(&host).rows[0].value, "Not set", "the next one starts blank");
    }

    #[tokio::test]
    async fn an_input_made_by_hand_is_renamed_hidden_and_deleted_after_asking() {
        let (mut host, _fakes, mut ui) = without_a_source();
        let mut m = host.modules().clone();
        m.add_input("Shield", None, None);
        host.apply(m);
        tap(&mut ui, &mut host, "Inputs");
        tap(&mut ui, &mut host, "Shield");
        let rows = ui.page(&host);
        assert_eq!(labels(&rows), ["Name", icon_row(), colour_row(), "Show in the list", "Move up", "Move down", "Remote", "Screen", delete_input()]);
        assert_eq!(rows.rows[0].dot, Dot::None, "its name is not a change from anything");
        assert!(matches!(tap(&mut ui, &mut host, "Name"), Effect::Text { title, .. } if title == "Shield"));
        type_text(&mut ui, &mut host, "Nvidia Shield");
        assert_eq!(ui.page(&host).title, "Nvidia Shield");
        tap(&mut ui, &mut host, "Show in the list");
        ui.back();
        assert_eq!(ui.page(&host).rows[0].detail, "Hidden");
        ui.back();
        assert_eq!(ui.page(&host).rows[ROOT_INPUTS].value, "None", "hidden ones are not shown");
        tap(&mut ui, &mut host, "Inputs");
        tap(&mut ui, &mut host, "Nvidia Shield");

        tap(&mut ui, &mut host, delete_input());
        assert_eq!((ui.page(&host).title.as_str(), labels(&ui.page(&host))), ("Delete Nvidia Shield?", vec![delete_input(), "Cancel"]));
        tap(&mut ui, &mut host, "Cancel");
        assert_eq!(ui.page(&host).title, "Nvidia Shield");
        tap(&mut ui, &mut host, delete_input());
        tap(&mut ui, &mut host, delete_input());
        assert!(host.inputs().is_empty() && host.modules().inputs.is_empty());
        assert_eq!(labels(&ui.page(&host)), [add_input()], "back on the list it was deleted from");
    }

    #[tokio::test]
    async fn an_input_is_given_a_mark_and_a_colour_from_grids_that_open_on_the_choice() {
        let (mut host, _fakes, mut ui) = without_a_source();
        let mut m = host.modules().clone();
        let id = m.add_input("Shield", None, None).unwrap();
        host.apply(m);
        tap(&mut ui, &mut host, "Inputs");
        tap(&mut ui, &mut host, "Shield");
        assert_eq!(ui.page(&host).rows[1].value, automatic());

        tap(&mut ui, &mut host, icon_row());
        let page = ui.page(&host);
        assert!(page.rows.is_empty() && page.grid.len() == 1 + marks::all().count());
        assert_eq!((page.grid[0].name, page.grid[0].checked, page.focus), (automatic(), true, 0));
        assert_eq!(page.grid[0].mark, marks::guess("Shield").path, "Automatic shows the mark it would have");
        assert_eq!(page.grid[1].section, marks::SECTIONS[0].name);
        let nvidia = page.grid.iter().position(|t| t.name == "Nvidia").unwrap();
        pick_tile(&mut ui, &mut host, nvidia);
        assert_eq!(host.current(&id).unwrap().icon.as_deref(), Some("nvidia"));
        assert_eq!((ui.page(&host).title.as_str(), ui.page(&host).rows[1].value.as_str()), ("Shield", "Nvidia"));
        tap(&mut ui, &mut host, icon_row());
        assert_eq!(ui.page(&host).focus, nvidia, "opens on the one it has");
        ui.back();

        tap(&mut ui, &mut host, colour_row());
        let green = ui.page(&host).grid.iter().position(|t| t.name == "Green").unwrap();
        pick_tile(&mut ui, &mut host, green);
        assert_eq!((host.current(&id).unwrap().colour.as_deref(), ui.page(&host).rows[2].value.as_str()), (Some("green"), "Green"));
        tap(&mut ui, &mut host, colour_row());
        pick_tile(&mut ui, &mut host, 0);
        assert_eq!(host.current(&id).unwrap().colour, None, "Automatic takes it away");
    }

    #[tokio::test]
    async fn a_devices_inputs_can_be_hidden_but_not_deleted_and_hand_made_ones_join_them() {
        let (mut host, _fakes, mut ui) = setup();
        let mut m = host.modules().clone();
        m.add_input("Shield", None, None);
        host.apply(m);
        tap(&mut ui, &mut host, "Inputs");
        assert_eq!(labels(&ui.page(&host)), ["TV", "KODI", "Shield", add_input()]);
        tap(&mut ui, &mut host, "KODI");
        assert_eq!(labels(&ui.page(&host)), ["Name", icon_row(), colour_row(), "Show in the list", "Move up", "Move down", "Remote", "Screen"]);
        tap(&mut ui, &mut host, "Move down");
        ui.back();
        assert_eq!(labels(&ui.page(&host)), ["TV", "Shield", "KODI", add_input()], "moved past the hand-made one: one list");
    }

    #[tokio::test]
    async fn a_source_with_no_inputs_yet_is_waited_for_and_adding_is_still_offered() {
        let fakes = Fakes::default();
        let mut m = Modules::default();
        m.add_driver("fake-global", Default::default());
        m.bind(Role::Source, Some(Binding { driver: "fake-global".into(), target: "receiver".into() }));
        let mut host = Host::new(fakes.registry(), m);
        let mut ui = Integrations::default();
        ui.open();
        tap(&mut ui, &mut host, "Inputs");
        assert_eq!(labels(&ui.page(&host)), [waiting_row(), add_input()]);
        assert_eq!(ui.pick(0, &host), Effect::Stay);
        assert_eq!(ui.page(&host).title, "Inputs", "the waiting row leads nowhere");
        tap(&mut ui, &mut host, add_input());
        assert_eq!(ui.page(&host).title, add_input());
    }

    #[tokio::test]
    async fn the_inputs_row_counts_what_is_shown() {
        let (mut host, _fakes, ui) = setup();
        assert_eq!(ui.page(&host).rows[ROOT_INPUTS].value, "2 shown");
        let mut m = host.modules().clone();
        m.set_hidden("TV", true);
        m.set_hidden("KODI", true);
        host.apply(m);
        assert_eq!(ui.page(&host).rows[ROOT_INPUTS].value, "None");
    }

    #[tokio::test]
    async fn power_is_a_third_row_that_follows_inputs_until_picked() {
        let (mut host, _fakes, mut ui) = setup();
        tap(&mut ui, &mut host, "Global control");
        let page = ui.page(&host);
        assert_eq!(labels(&page), ["Volume", "Inputs", "Power", "Voice", key_actions()]);
        assert_eq!(page.rows[2].value, "receiver", "follows the inputs binding");
        tap(&mut ui, &mut host, "Power");
        ui.targets_loaded("fake-global", TargetKind::MediaPlayer, vec![Target { id: "media_player.tv".into(), name: "TV".into() }]);
        tap(&mut ui, &mut host, "TV");
        assert_eq!(host.modules().global.power, Some(Binding { driver: "fake-global".into(), target: "media_player.tv".into() }));
        assert_eq!(host.modules().global.source.as_ref().unwrap().target, "receiver", "inputs untouched");
        assert_eq!(ui.page(&host).rows[2].value, "TV", "by the name its driver gave");
    }

    #[tokio::test]
    async fn removing_asks_first_and_back_leaves_from_the_top() {
        let (mut host, _fakes, mut ui) = setup();
        tap(&mut ui, &mut host, manage_row());
        tap(&mut ui, &mut host, "Fake");
        tap(&mut ui, &mut host, "Remove Fake");
        tap(&mut ui, &mut host, "Cancel");
        assert_eq!(ui.page(&host).title, "Fake");
        tap(&mut ui, &mut host, "Remove Fake");
        tap(&mut ui, &mut host, "Remove Fake");
        assert!(host.modules().drivers.is_empty() && host.modules().global.source.is_none());
        assert_eq!(ui.page(&host).title, manage_row(), "back on the list it was removed from");
        assert_eq!(ui.back(), Effect::Stay);
        assert_eq!(ui.page(&host).title, "Integrations");
        assert_eq!(ui.back(), Effect::Leave);
    }

    fn pairable() -> (Host, Integrations) {
        let mut m = Modules::default();
        m.add_driver(FAKE_PAIRABLE.id, Default::default());
        let host = Host::new(Fakes::default().registry(), m);
        let mut ui = Integrations::default();
        ui.open();
        (host, ui)
    }

    #[tokio::test]
    async fn credentials_are_not_rows_and_pairing_has_its_own() {
        let (mut host, mut ui) = pairable();
        tap(&mut ui, &mut host, manage_row());
        tap(&mut ui, &mut host, "Pairable");
        assert_eq!(labels(&ui.page(&host)), ["Host", "Pair", "Remove Pairable"]);
    }

    #[tokio::test]
    async fn setting_the_host_starts_pairing_and_the_code_finishes_it() {
        let (mut host, mut ui) = pairable();
        tap(&mut ui, &mut host, manage_row());
        tap(&mut ui, &mut host, "Pairable");
        assert!(matches!(tap(&mut ui, &mut host, "Host"), Effect::Text { .. }));
        let Effect::Pair { driver, apply: Some(m) } = ui.text_entered("10.0.0.5", &host) else { panic!("goes on to pairing") };
        assert_eq!(driver, FAKE_PAIRABLE.id);
        host.apply(m);
        assert_eq!(ui.page(&host).title, "Pair Pairable");
        assert_eq!(labels(&ui.page(&host)), ["Contacting Pairable…"]);

        let Effect::Code { len, .. } = ui.pair_started(Ok(()), &host) else { panic!("asks for the code") };
        assert_eq!(len, 6);
        assert_eq!(ui.text_entered("1A2B3C", &host), Effect::Finish { code: "1A2B3C".into() });
        assert_eq!(labels(&ui.page(&host)), ["Checking the code…"]);

        let Effect::Code { caption, .. } = ui.pair_checked(Err(PairError::WrongCode), &host) else { panic!("asks again") };
        assert_eq!(caption, "Wrong code, try again");
        assert_eq!(ui.text_entered("1A2B3D", &host), Effect::Finish { code: "1A2B3D".into() });

        let Effect::Apply(m) = ui.pair_checked(Ok(vec![(FAKE_PAIRABLE_CREDENTIAL, "secret".into())]), &host) else { panic!("stores the credentials") };
        host.apply(m);
        assert_eq!(host.modules().drivers[FAKE_PAIRABLE.id].text(FAKE_PAIRABLE_CREDENTIAL).as_deref(), Some("secret"));
        assert_eq!(ui.page(&host).title, "Pairable", "back on the driver's page");
    }

    #[tokio::test]
    async fn a_failed_pairing_can_be_tried_again_and_a_paired_driver_is_not_paired_on_host_edit() {
        let (mut host, mut ui) = pairable();
        tap(&mut ui, &mut host, manage_row());
        tap(&mut ui, &mut host, "Pairable");
        let Effect::Pair { .. } = tap(&mut ui, &mut host, "Pair") else { panic!("starts pairing") };
        assert_eq!(ui.pair_started(Err(PairError::Failed("No answer".into())), &host), Effect::Stay);
        assert_eq!(ui.page(&host).rows[0].detail, "No answer");
        assert!(matches!(tap(&mut ui, &mut host, "Try again"), Effect::Pair { apply: None, .. }));
        ui.back();
        assert_eq!(ui.page(&host).title, "Pairable");

        let mut m = host.modules().clone();
        m.set_field(FAKE_PAIRABLE.id, FAKE_PAIRABLE.field(FAKE_PAIRABLE_CREDENTIAL).unwrap(), "secret");
        host.apply(m);
        tap(&mut ui, &mut host, "Host");
        assert!(matches!(ui.text_entered("10.0.0.6", &host), Effect::Apply(_)), "already paired: just saved");
    }

    #[tokio::test]
    async fn power_can_be_bound_to_a_driver_that_offers_it() {
        let (mut host, mut ui) = pairable();
        tap(&mut ui, &mut host, "Global control");
        assert_eq!(ui.page(&host).rows[2].value, "None");
        tap(&mut ui, &mut host, "Power");
        assert_eq!(labels(&ui.page(&host)), ["None", "Pairable"]);
        tap(&mut ui, &mut host, "Pairable");
        assert_eq!(host.modules().global.power, Some(Binding { driver: FAKE_PAIRABLE.id.into(), target: FAKE_PAIRABLE.id.into() }));
        assert_eq!(ui.page(&host).rows[2].value, "Pairable");
        tap(&mut ui, &mut host, "Power");
        assert!(ui.page(&host).rows[1].checked);
        tap(&mut ui, &mut host, "None");
        assert_eq!(host.modules().global.power, None);
    }

    fn scripts() -> Vec<Target> {
        vec![Target { id: "script.movie_night".into(), name: "Movie night".into() }, Target { id: "script.goodnight".into(), name: "Goodnight".into() }]
    }

    /// Opens Key actions with the ring on `key`, and its action screen when the key takes one.
    fn open_key(ui: &mut Integrations, host: &mut Host, key: PhysicalKey) {
        tap(ui, host, "Global control");
        tap(ui, host, key_actions());
        ui.key = key;
        ui.pick(0, host);
    }

    #[tokio::test]
    async fn a_key_is_given_a_script_renamed_given_a_mark_and_cleared() {
        let (mut host, _fakes, mut ui) = setup();
        let page = {
            tap(&mut ui, &mut host, "Global control");
            ui.page(&host)
        };
        assert_eq!((page.rows[4].head, page.rows[4].value.as_str(), page.rows[4].detail.as_str()), ("Custom", "None", "Hold a key to run Fake"));
        tap(&mut ui, &mut host, key_actions());
        assert_eq!(ui.page(&host).keypad.as_ref().map(|k| (k.focused, k.sheet)), Some((PhysicalKey::Play, false)));
        assert_eq!(labels(&ui.page(&host)), ["No action"]);
        ui.key = PhysicalKey::Stop;
        assert_eq!(labels(&ui.page(&host)), ["No action"]);

        ui.pick(0, &host);
        let page = ui.page(&host);
        assert_eq!((page.title.as_str(), labels(&page), page.keypad.as_ref().map(|k| k.sheet)), ("Stop", vec!["Run a script", "Press a button", "Activate a scene"], Some(true)));
        assert_eq!(page.rows[0].head, "When held");
        assert_eq!(tap(&mut ui, &mut host, "Run a script"), Effect::Load { driver: "fake-global".into(), kind: TargetKind::Script });
        ui.targets_loaded("fake-global", TargetKind::Script, scripts());
        tap(&mut ui, &mut host, "Goodnight");
        let hold = host.modules().global.holds[&Button::Stop].clone();
        assert_eq!((hold.binding.target.as_str(), hold.name.as_str(), hold.mark.as_str()), ("script.goodnight", "Goodnight", marks::GENERIC.id));
        assert_eq!(labels(&ui.page(&host)), ["Runs", "Name", icon_row(), "Remove"], "back on the action screen, which now shows it");
        assert_eq!(ui.page(&host).rows[0].value, "Goodnight");

        assert!(matches!(tap(&mut ui, &mut host, "Name"), Effect::Text { title, text, .. } if title == "Stop" && text == "Goodnight"));
        type_text(&mut ui, &mut host, " Night ");
        assert_eq!(host.modules().global.holds[&Button::Stop].name, "Night");
        assert!(matches!(type_text_blank(&mut ui, &mut host), Effect::Stay), "a blank name changes nothing");

        tap(&mut ui, &mut host, icon_row());
        let page = ui.page(&host);
        assert!(page.rows.is_empty() && page.grid.len() == marks::all().count(), "every mark, and no Automatic");
        let tv = page.grid.iter().position(|t| t.name == "TV").unwrap();
        pick_tile(&mut ui, &mut host, tv);
        assert_eq!(host.modules().global.holds[&Button::Stop].mark, "tv");
        assert_eq!(ui.page(&host).rows[2].value, "TV");

        tap(&mut ui, &mut host, "Runs");
        assert_eq!(ui.page(&host).title, run_label(TargetKind::Script));
        ui.targets_loaded("fake-global", TargetKind::Script, scripts());
        tap(&mut ui, &mut host, "Movie night");
        let hold = &host.modules().global.holds[&Button::Stop];
        assert_eq!((hold.binding.target.as_str(), hold.name.as_str(), hold.mark.as_str()), ("script.movie_night", "Night", "tv"), "a new target keeps the name and mark");

        tap(&mut ui, &mut host, "Remove");
        assert!(host.modules().global.holds.is_empty());
        assert_eq!(ui.page(&host).keypad.map(|k| k.sheet), Some(false), "back on the keypad");
    }

    fn type_text_blank(ui: &mut Integrations, host: &mut Host) -> Effect {
        ui.editing = Some(Editing::Hold(Button::Stop));
        type_text(ui, host, "  ")
    }

    #[tokio::test]
    async fn a_locked_key_opens_nothing_and_says_why() {
        let (mut host, _fakes, mut ui) = setup();
        tap(&mut ui, &mut host, "Global control");
        tap(&mut ui, &mut host, key_actions());
        for (key, why) in [(PhysicalKey::Home, "Belongs to Global control"), (PhysicalKey::Menu, "Opens Settings"), (PhysicalKey::Voice, "Push to talk"), (PhysicalKey::Left, "Moves around every screen")] {
            ui.key = key;
            let page = ui.page(&host);
            assert_eq!((page.rows[0].label.as_str(), page.rows[0].detail.as_str(), page.rows[0].glyph), ("Locked", why, RowGlyph::Lock));
            assert_eq!(ui.pick(0, &host), Effect::Stay);
            assert_eq!(ui.page(&host).keypad.map(|k| k.sheet), Some(false), "{key:?} opened nothing");
        }
        let markers = ui.page(&host).keypad.unwrap().markers;
        assert!(markers.iter().any(|m| m.key == PhysicalKey::Power && m.badge == KeyBadge::Locked));
        assert!(!markers.iter().any(|m| m.key == PhysicalKey::Play));
    }

    #[tokio::test]
    async fn channel_keys_warn_that_a_hold_replaces_what_it_did() {
        let (mut host, _fakes, mut ui) = setup();
        open_key(&mut ui, &mut host, PhysicalKey::ChannelUp);
        let page = ui.page(&host);
        assert!(page.note.starts_with("Holding channel up keeps changing channel"));
        tap(&mut ui, &mut host, "Press a button");
        ui.targets_loaded("fake-global", TargetKind::Button, vec![Target { id: "button.garage".into(), name: "Garage".into() }]);
        tap(&mut ui, &mut host, "Garage");
        assert_eq!(host.modules().global.holds[&Button::ChannelUp].mark, marks::CONTROLLER.id);
        assert_eq!(ui.page(&host).rows[0].label, "Presses");
        assert_eq!(ui.page(&host).note, "");
        ui.back();
        let page = ui.page(&host);
        assert_eq!((page.rows[0].warn, page.rows[0].detail.as_str()), (true, "Replaces: holding keeps changing channel"));
        assert!(page.keypad.unwrap().markers.iter().any(|m| m.key == PhysicalKey::ChannelUp && m.badge == KeyBadge::Replaces));
    }

    #[tokio::test]
    async fn without_a_driver_for_actions_the_screen_says_to_add_one() {
        let (mut host, _fakes, mut ui) = without_a_source();
        open_key(&mut ui, &mut host, PhysicalKey::Play);
        assert_eq!(labels(&ui.page(&host)), ["Add Home Assistant first"]);
        assert_eq!(ui.pick(0, &host), Effect::Stay);
    }

    #[tokio::test]
    async fn resetting_clears_the_roles_and_every_key_action() {
        let (mut host, _fakes, mut ui) = setup();
        open_key(&mut ui, &mut host, PhysicalKey::Play);
        tap(&mut ui, &mut host, "Run a script");
        ui.targets_loaded("fake-global", TargetKind::Script, scripts());
        tap(&mut ui, &mut host, "Goodnight");
        ui.back();
        ui.back();
        let page = ui.page(&host);
        assert!(page.reset);
        assert_eq!(page.rows[4].value, "1");
        assert_eq!(page.rows[4].detail, "1 key runs an action");
        let Effect::Apply(m) = ui.reset(&host) else { panic!("applies") };
        host.apply(m);
        assert_eq!(host.modules().global, Default::default());
        assert!(host.modules().drivers.contains_key("fake-global"), "the drivers stay");
        assert_eq!(ui.page(&host).rows[0].value, "None");
        assert!(!ui.page(&host).keypad.is_some());
    }

    #[tokio::test]
    async fn the_ring_steps_and_jumps_only_on_the_keypad_and_to_keys_the_remote_has() {
        let (mut host, _fakes, mut ui) = setup();
        let places = vec![Place { key: PhysicalKey::Play, x: 0.0, y: 100.0, w: 50.0, h: 50.0 }, Place { key: PhysicalKey::Next, x: 100.0, y: 100.0, w: 50.0, h: 50.0 }, Place { key: PhysicalKey::Home, x: 0.0, y: 0.0, w: 150.0, h: 50.0 }];
        ui.step(NavKey::Right, &places);
        assert_eq!(ui.key, PhysicalKey::Play, "not on the keypad yet");
        tap(&mut ui, &mut host, "Global control");
        tap(&mut ui, &mut host, key_actions());
        ui.step(NavKey::Right, &places);
        assert_eq!(ui.key, PhysicalKey::Next);
        ui.step(NavKey::Up, &places);
        assert_eq!(ui.key, PhysicalKey::Home);
        ui.jump(PhysicalKey::Stop, &places);
        assert_eq!(ui.key, PhysicalKey::Home, "the remote has no such key");
        ui.jump(PhysicalKey::Play, &places);
        assert_eq!(ui.key, PhysicalKey::Play);
        assert_eq!(ui.tap_key(PhysicalKey::Next, &host), Effect::Stay);
        assert_eq!(ui.key, PhysicalKey::Next, "a touch moves the ring");
        ui.tap_key(PhysicalKey::Next, &host);
        assert!(matches!(ui.page(&host).keypad, Some(Keypad { sheet: true, .. })), "and a second opens the key");
        ui.step(NavKey::Left, &places);
        assert_eq!(ui.key, PhysicalKey::Next, "the ring stays put under an action screen");
    }
}
