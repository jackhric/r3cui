//! The on-screen keyboard, driven by the d-pad (and touch). Pure state and layout; the window draws what this
//! produces. What is being typed (`InputKind`) picks the quick keys above the keys, the extra key beside space, the
//! action key and whether the text is masked.

use crate::i18n;
use crate::{InputKind, KeyStyle, NavKey};

const DIGITS: &str = "1234567890";
const LETTERS: [&str; 3] = ["qwertyuiop", "asdfghjkl", "zxcvbnm"];
const SYMBOLS: [&str; 3] = ["@#$%&*-_/=", "!?.,:;'\"+", "()[]{}~"];
/// Layout is in columns, one letter key wide each; ten across the screen.
const COLS: f32 = 10.0;
const SIDE_W: f32 = 1.5;
const SPACE_AT: f32 = 1.5;
const SPACE_W: f32 = 4.5;
const EXTRA_AT: f32 = 6.0;
const ACTION_AT: f32 = 7.5;
const ACTION_W: f32 = 2.5;
/// The digit row, three rows of letters or symbols, and the bottom row; Slint lays out `Layout.key-rows` of them.
const BOTTOM_ROW: usize = 4;
/// Where the d-pad starts in the letter rows: the `g`.
const HOME: (usize, usize) = (2, 4);
/// WPA2 passphrases are 8 to 63 characters.
pub const MIN_LEN: usize = 8;
const WIFI_MAX: usize = 63;
const MAX_LEN: usize = 256;
const MASK: char = '•';

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    Http,
    Https,
}

impl Scheme {
    const ALL: [Scheme; 2] = [Scheme::Http, Scheme::Https];

    fn prefix(self) -> &'static str {
        match self {
            Scheme::Http => "http://",
            Scheme::Https => "https://",
        }
    }
}

/// A key above the keyboard that types more than a character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quick {
    Insert(&'static str),
    /// Replaces the address's scheme when it has one, else goes at the start.
    Scheme(Scheme),
}

impl Quick {
    fn label(self) -> &'static str {
        match self {
            Quick::Insert(s) => s,
            Quick::Scheme(s) => s.prefix(),
        }
    }
}

const PASSWORD_QUICK: [Quick; 6] =
    [Quick::Insert("@"), Quick::Insert("#"), Quick::Insert("$"), Quick::Insert("!"), Quick::Insert("-"), Quick::Insert("_")];
const URL_QUICK: [Quick; 6] =
    [Quick::Scheme(Scheme::Http), Quick::Scheme(Scheme::Https), Quick::Insert("."), Quick::Insert("/"), Quick::Insert(":"), Quick::Insert(".local")];
const EMAIL_QUICK: [Quick; 8] = [
    Quick::Insert("@"),
    Quick::Insert("."),
    Quick::Insert("-"),
    Quick::Insert("_"),
    Quick::Insert(".com"),
    Quick::Insert("gmail.com"),
    Quick::Insert("outlook.com"),
    Quick::Insert("icloud.com"),
];

fn quick_keys(kind: InputKind) -> &'static [Quick] {
    match kind {
        InputKind::Password => &PASSWORD_QUICK,
        InputKind::Url => &URL_QUICK,
        InputKind::Email => &EMAIL_QUICK,
        InputKind::Text => &[],
    }
}

/// The key beside space.
fn extra_key(kind: InputKind) -> char {
    match kind {
        InputKind::Password | InputKind::Text => '.',
        InputKind::Url => '/',
        InputKind::Email => '@',
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Join,
    Done,
    Next,
    Save,
    Pair,
}

impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Action::Join => i18n::tr("Join"),
            Action::Done => i18n::tr("Done"),
            Action::Next => i18n::tr("Next"),
            Action::Save => i18n::tr("Save"),
            Action::Pair => i18n::tr("Pair"),
        }
    }

    pub fn for_kind(kind: InputKind) -> Self {
        match kind {
            InputKind::Password | InputKind::Url => Action::Done,
            InputKind::Email => Action::Next,
            InputKind::Text => Action::Save,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Char,
    Shift,
    Mode,
    Space,
    Delete,
    Action,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Stay,
    /// BACK on an empty field.
    Leave,
    /// The action key.
    Done(String),
}

pub struct Cell {
    pub label: String,
    pub kind: Kind,
    pub style: KeyStyle,
    pub focused: bool,
    pub row: usize,
    pub x: f32,
    pub w: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Slot {
    Char(char),
    Shift,
    Mode,
    Space,
    Delete,
    Action,
    Quick(Quick),
    Eye,
}

#[derive(Clone, Copy)]
struct Key {
    slot: Slot,
    x: f32,
    w: f32,
}

pub struct Keyboard {
    kind: InputKind,
    text: String,
    shift: bool,
    symbols: bool,
    reveal: bool,
    focus: (usize, usize),
    /// The column up and down aim for, kept from the last sideways move so a key and the one above it swap places.
    want: f32,
    /// The least text the action key accepts, and its label.
    min_len: usize,
    max_len: usize,
    action: Action,
    /// A password is typed from nothing, so BACK rubs out; other text starts filled in, so BACK cancels.
    rub_out: bool,
}

impl Default for Keyboard {
    fn default() -> Self {
        Self::new()
    }
}

fn key(slot: Slot, x: f32, w: f32) -> Key {
    Key { slot, x, w }
}

fn run(chars: &str, x0: f32) -> impl Iterator<Item = Key> + '_ {
    chars.chars().enumerate().map(move |(i, c)| key(Slot::Char(c), x0 + i as f32, 1.0))
}

impl Keyboard {
    pub fn new() -> Self {
        let mut kb = Self {
            kind: InputKind::Password,
            text: String::new(),
            shift: false,
            symbols: false,
            reveal: false,
            focus: (0, 0),
            want: 0.0,
            min_len: MIN_LEN,
            max_len: WIFI_MAX,
            action: Action::Join,
            rub_out: true,
        };
        kb.reset();
        kb
    }

    /// Ready for a Wi-Fi password.
    pub fn reset(&mut self) {
        self.start(InputKind::Password, MIN_LEN, Action::Join, "");
        self.max_len = WIFI_MAX;
        self.rub_out = true;
    }

    /// Ready for other text, starting from `text`.
    pub fn start(&mut self, kind: InputKind, min_len: usize, action: Action, text: &str) {
        self.kind = kind;
        self.max_len = MAX_LEN;
        self.text = text.chars().take(MAX_LEN).collect();
        self.shift = false;
        self.symbols = false;
        self.reveal = false;
        self.min_len = min_len;
        self.action = action;
        self.rub_out = false;
        let rows = self.rows();
        self.at(&rows, self.lead() + HOME.0, HOME.1);
    }

    fn at(&mut self, rows: &[Vec<Key>], r: usize, c: usize) {
        self.focus = (r, c);
        self.want = rows[r][c].x + rows[r][c].w / 2.0;
    }

    #[cfg(test)]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// What the field shows: dots for a password that is not revealed.
    pub fn shown(&self) -> String {
        if self.has_eye() && !self.reveal {
            self.text.chars().map(|_| MASK).collect()
        } else {
            self.text.clone()
        }
    }

    pub fn has_eye(&self) -> bool {
        self.kind == InputKind::Password
    }

    pub fn revealed(&self) -> bool {
        self.reveal
    }

    pub fn ready(&self) -> bool {
        self.len() >= self.min_len
    }

    fn len(&self) -> usize {
        self.text.chars().count()
    }

    /// Rows above the grid: the eye, then the quick keys.
    fn lead(&self) -> usize {
        usize::from(self.has_eye()) + usize::from(!quick_keys(self.kind).is_empty())
    }

    fn strip_row(&self) -> Option<usize> {
        (!quick_keys(self.kind).is_empty()).then(|| usize::from(self.has_eye()))
    }

    fn rows(&self) -> Vec<Vec<Key>> {
        let mut rows = Vec::new();
        if self.has_eye() {
            rows.push(vec![key(Slot::Eye, COLS - 1.0, 1.0)]);
        }
        let quick = quick_keys(self.kind);
        if !quick.is_empty() {
            let w = COLS / quick.len() as f32;
            rows.push(quick.iter().enumerate().map(|(i, q)| key(Slot::Quick(*q), i as f32 * w, w)).collect());
        }
        rows.push(run(DIGITS, 0.0).collect());
        let set = if self.symbols { SYMBOLS } else { LETTERS };
        rows.push(run(set[0], (COLS - set[0].len() as f32) / 2.0).collect());
        rows.push(run(set[1], (COLS - set[1].len() as f32) / 2.0).collect());
        let mut third = vec![key(Slot::Shift, 0.0, SIDE_W)];
        third.extend(run(set[2], SIDE_W));
        third.push(key(Slot::Delete, COLS - SIDE_W, SIDE_W));
        rows.push(third);
        rows.push(vec![
            key(Slot::Mode, 0.0, SIDE_W),
            key(Slot::Space, SPACE_AT, SPACE_W),
            key(Slot::Char(extra_key(self.kind)), EXTRA_AT, SIDE_W),
            key(Slot::Action, ACTION_AT, ACTION_W),
        ]);
        rows
    }

    fn label_of(&self, slot: Slot) -> String {
        match slot {
            Slot::Char(c) if self.shift && !self.symbols => c.to_ascii_uppercase().to_string(),
            Slot::Char(c) => c.to_string(),
            Slot::Mode => if self.symbols { "abc" } else { "123" }.to_string(),
            Slot::Space => "space".to_string(),
            Slot::Action if self.ready() => self.action.label().to_string(),
            Slot::Action => format!("{} more", self.min_len - self.len()),
            Slot::Quick(q) => q.label().to_string(),
            Slot::Shift | Slot::Delete | Slot::Eye => String::new(),
        }
    }

    /// The grid's keys, in the order `tap` counts them.
    pub fn cells(&self) -> Vec<Cell> {
        let mut out = Vec::new();
        for (r, row) in self.rows().iter().enumerate().skip(self.lead()) {
            for (c, k) in row.iter().enumerate() {
                let (kind, style) = match k.slot {
                    Slot::Char(_) => (Kind::Char, KeyStyle::Char),
                    Slot::Shift => (Kind::Shift, if self.shift && !self.symbols { KeyStyle::ActionOn } else { KeyStyle::Action }),
                    Slot::Mode => (Kind::Mode, KeyStyle::Action),
                    Slot::Space => (Kind::Space, KeyStyle::Action),
                    Slot::Delete => (Kind::Delete, KeyStyle::Action),
                    Slot::Action => (Kind::Action, if self.ready() { KeyStyle::JoinReady } else { KeyStyle::JoinDim }),
                    Slot::Quick(_) | Slot::Eye => continue,
                };
                out.push(Cell { label: self.label_of(k.slot), kind, style, focused: self.focus == (r, c), row: r - self.lead(), x: k.x, w: k.w });
            }
        }
        out
    }

    /// The quick keys with whether each has the focus.
    pub fn quick(&self) -> Vec<(String, bool)> {
        let Some(row) = self.strip_row() else { return Vec::new() };
        quick_keys(self.kind).iter().enumerate().map(|(i, q)| (q.label().to_string(), self.focus == (row, i))).collect()
    }

    pub fn eye_focused(&self) -> bool {
        self.has_eye() && self.focus == (0, 0)
    }

    pub fn key(&mut self, key: NavKey) -> Outcome {
        let (r, c) = self.focus;
        let rows = self.rows();
        match key {
            NavKey::Left => self.at(&rows, r, (c + rows[r].len() - 1) % rows[r].len()),
            NavKey::Right => self.at(&rows, r, (c + 1) % rows[r].len()),
            NavKey::Up => self.move_row(&rows, (r + rows.len() - 1) % rows.len()),
            NavKey::Down => self.move_row(&rows, (r + 1) % rows.len()),
            NavKey::Ok => return self.press(rows[r][c].slot),
            NavKey::Back if !self.rub_out => return Outcome::Leave,
            NavKey::Back => {
                if self.text.pop().is_none() {
                    return Outcome::Leave;
                }
            }
        }
        Outcome::Stay
    }

    /// Touch on grid key `index`, counted in the order `cells()` returns them.
    pub fn tap(&mut self, index: usize) -> Outcome {
        let rows = self.rows();
        let mut i = index;
        for (r, row) in rows.iter().enumerate().skip(self.lead()) {
            if i < row.len() {
                self.at(&rows, r, i);
                return self.press(row[i].slot);
            }
            i -= row.len();
        }
        Outcome::Stay
    }

    pub fn tap_quick(&mut self, index: usize) -> Outcome {
        let Some(row) = self.strip_row() else { return Outcome::Stay };
        let Some(q) = quick_keys(self.kind).get(index) else { return Outcome::Stay };
        let rows = self.rows();
        self.at(&rows, row, index);
        self.press(Slot::Quick(*q))
    }

    /// Back at what was typed to mend it: the focus goes to Delete.
    pub fn focus_delete(&mut self) {
        let rows = self.rows();
        let found = rows.iter().enumerate().find_map(|(r, row)| row.iter().position(|k| k.slot == Slot::Delete).map(|c| (r, c)));
        if let Some((r, c)) = found {
            self.at(&rows, r, c);
        }
    }

    pub fn tap_eye(&mut self) -> Outcome {
        if self.has_eye() {
            let rows = self.rows();
            self.at(&rows, 0, 0);
            self.press(Slot::Eye)
        } else {
            Outcome::Stay
        }
    }

    /// Up and down land on the key that covers the column aimed for, so a key and the one above it swap places;
    /// where none covers it, the nearest centre.
    fn move_row(&mut self, rows: &[Vec<Key>], to: usize) {
        let centre = self.want;
        let target = &rows[to];
        let at = target
            .iter()
            .position(|k| k.x <= centre && centre < k.x + k.w)
            .or_else(|| {
                let d = |k: &Key| (k.x + k.w / 2.0 - centre).abs();
                (0..target.len()).min_by(|&a, &b| d(&target[a]).total_cmp(&d(&target[b])))
            })
            .unwrap_or(0);
        self.focus = (to, at);
    }

    fn press(&mut self, slot: Slot) -> Outcome {
        match slot {
            Slot::Char(c) => {
                self.push_str(&if self.shift && !self.symbols { c.to_ascii_uppercase() } else { c }.to_string());
                self.shift = false;
            }
            Slot::Space => self.push_str(" "),
            Slot::Shift => self.shift = !self.shift && !self.symbols,
            Slot::Mode => {
                self.symbols = !self.symbols;
                self.shift = false;
                let rows = self.rows();
                self.at(&rows, self.lead() + BOTTOM_ROW, 0);
            }
            Slot::Delete => {
                self.text.pop();
            }
            Slot::Eye => self.reveal = !self.reveal,
            Slot::Quick(Quick::Insert(s)) => self.push_str(s),
            Slot::Quick(Quick::Scheme(scheme)) => self.set_scheme(scheme),
            Slot::Action if self.ready() => return Outcome::Done(self.text.clone()),
            Slot::Action => {}
        }
        Outcome::Stay
    }

    fn push_str(&mut self, s: &str) {
        if self.len() + s.chars().count() <= self.max_len {
            self.text.push_str(s);
        }
    }

    fn set_scheme(&mut self, scheme: Scheme) {
        let rest = Scheme::ALL.iter().find_map(|s| self.text.strip_prefix(s.prefix())).unwrap_or(&self.text);
        let text = format!("{}{rest}", scheme.prefix());
        if text.chars().count() <= self.max_len {
            self.text = text;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [InputKind; 4] = [InputKind::Password, InputKind::Url, InputKind::Text, InputKind::Email];

    fn of(kind: InputKind, text: &str) -> Keyboard {
        let mut kb = Keyboard::new();
        kb.start(kind, 0, Action::for_kind(kind), text);
        kb
    }

    fn run(kb: &mut Keyboard, keys: &[NavKey]) -> Outcome {
        keys.iter().map(|k| kb.key(*k)).last().unwrap_or(Outcome::Stay)
    }

    fn index_of(kb: &Keyboard, label: &str) -> usize {
        kb.cells().iter().position(|c| c.label == label).unwrap_or_else(|| panic!("no key {label:?}"))
    }

    fn type_label(kb: &mut Keyboard, label: &str) {
        let i = index_of(kb, label);
        kb.tap(i);
    }

    fn focused(kb: &Keyboard) -> String {
        if let Some((label, _)) = kb.quick().into_iter().find(|(_, f)| *f) {
            return label;
        }
        if kb.eye_focused() {
            return "eye".into();
        }
        kb.cells().into_iter().find(|c| c.focused).map(|c| c.label).unwrap_or_default()
    }

    #[test]
    fn every_kind_has_the_full_grid_and_its_own_extras() {
        for kind in ALL {
            let kb = of(kind, "");
            let cells = kb.cells();
            assert_eq!(cells.iter().map(|c| c.row).max(), Some(BOTTOM_ROW), "{kind:?}");
            assert_eq!(cells.len(), 10 + 10 + 9 + 9 + 4, "{kind:?}");
            assert!(cells.iter().all(|c| c.x >= 0.0 && c.x + c.w <= COLS), "{kind:?} stays on screen");
        }
        let labels = |kind| of(kind, "").quick().into_iter().map(|(l, _)| l).collect::<Vec<_>>();
        assert_eq!(labels(InputKind::Password), ["@", "#", "$", "!", "-", "_"]);
        assert_eq!(labels(InputKind::Url), ["http://", "https://", ".", "/", ":", ".local"]);
        assert_eq!(labels(InputKind::Email), ["@", ".", "-", "_", ".com", "gmail.com", "outlook.com", "icloud.com"]);
        assert!(labels(InputKind::Text).is_empty());
        let beside_space = |kind| {
            let kb = of(kind, "");
            let space = index_of(&kb, "space");
            kb.cells()[space + 1].label.clone()
        };
        assert_eq!(beside_space(InputKind::Url), "/");
        assert_eq!(beside_space(InputKind::Email), "@");
        assert_eq!(beside_space(InputKind::Password), ".");
        assert_eq!(ALL.map(|k| of(k, "").has_eye()), [true, false, false, false], "only a password has the eye");
    }

    #[test]
    fn the_action_key_is_named_by_what_is_typed() {
        let action = |kind| of(kind, "x").cells().last().map(|c| c.label.clone());
        assert_eq!(action(InputKind::Url).as_deref(), Some("Done"));
        assert_eq!(action(InputKind::Email).as_deref(), Some("Next"));
        assert_eq!(action(InputKind::Text).as_deref(), Some("Save"));
    }

    #[test]
    fn starts_on_g_and_types() {
        let mut kb = Keyboard::new();
        assert_eq!(focused(&kb), "g");
        run(&mut kb, &[NavKey::Ok, NavKey::Right, NavKey::Ok]);
        assert_eq!(kb.text(), "gh");
    }

    #[test]
    fn rows_wrap_sideways() {
        let mut kb = of(InputKind::Text, "");
        run(&mut kb, &[NavKey::Up, NavKey::Left, NavKey::Left, NavKey::Left, NavKey::Left, NavKey::Left]);
        assert_eq!(focused(&kb), "q");
        kb.key(NavKey::Left);
        assert_eq!(focused(&kb), "p", "left of q wraps to p");
    }

    #[test]
    fn up_and_down_keep_their_column_and_undo_each_other() {
        let mut kb = of(InputKind::Text, "");
        run(&mut kb, &[NavKey::Left, NavKey::Left, NavKey::Left, NavKey::Left]);
        assert_eq!(focused(&kb), "a");
        let path = [(NavKey::Up, "w"), (NavKey::Up, "2"), (NavKey::Down, "w"), (NavKey::Down, "a"), (NavKey::Down, ""), (NavKey::Up, "a")];
        for (key, to) in path {
            kb.key(key);
            assert_eq!(focused(&kb), to, "{key:?}");
        }
        let mut kb = of(InputKind::Text, "");
        run(&mut kb, &[NavKey::Down, NavKey::Down]);
        assert_eq!(focused(&kb), "space", "g's column holds space on the bottom row");
        run(&mut kb, &[NavKey::Up, NavKey::Up]);
        assert_eq!(focused(&kb), "g", "and up again lands on g, not a neighbour");
    }

    #[test]
    fn the_column_is_kept_across_a_short_row_and_forgotten_after_a_sideways_move() {
        let mut kb = of(InputKind::Text, "");
        run(&mut kb, &[NavKey::Up, NavKey::Up, NavKey::Right, NavKey::Right, NavKey::Right, NavKey::Right]);
        assert_eq!(focused(&kb), "0");
        run(&mut kb, &[NavKey::Down, NavKey::Down]);
        assert_eq!(focused(&kb), "l", "no key covers the far column on the home row: the nearest");
        kb.key(NavKey::Down);
        assert_eq!(focused(&kb), "", "the delete key");
        run(&mut kb, &[NavKey::Left, NavKey::Up]);
        assert_eq!(focused(&kb), "k", "m is under k: the column follows the sideways move");
    }

    #[test]
    fn shift_applies_to_one_letter() {
        let mut kb = of(InputKind::Text, "");
        let shift = kb.cells().iter().position(|c| c.kind == Kind::Shift).unwrap();
        kb.tap(shift);
        type_label(&mut kb, "Z");
        type_label(&mut kb, "z");
        assert_eq!(kb.text(), "Zz");
    }

    #[test]
    fn the_action_waits_for_the_least_length_and_counts_down() {
        let mut kb = Keyboard::new();
        let action = |kb: &Keyboard| kb.cells().into_iter().last().unwrap();
        assert_eq!((action(&kb).label.as_str(), action(&kb).style), ("8 more", KeyStyle::JoinDim));
        for _ in 0..7 {
            type_label(&mut kb, "g");
        }
        let last = kb.cells().len() - 1;
        assert_eq!(action(&kb).label, "1 more");
        assert_eq!(kb.tap(last), Outcome::Stay);
        type_label(&mut kb, "g");
        assert_eq!((action(&kb).label.as_str(), action(&kb).style), ("Join", KeyStyle::JoinReady));
        assert_eq!(kb.tap(last), Outcome::Done("gggggggg".to_string()));
    }

    #[test]
    fn focus_can_return_to_delete_with_the_text_kept() {
        let mut kb = Keyboard::new();
        kb.key(NavKey::Ok);
        kb.key(NavKey::Ok);
        let typed = kb.text().to_string();
        kb.focus_delete();
        assert_eq!(kb.text(), typed);
        kb.key(NavKey::Ok);
        assert_eq!(kb.text().len(), typed.len() - 1, "OK now rubs out");
    }

    #[test]
    fn a_wifi_password_stops_at_63_characters_and_other_text_does_not() {
        let mut kb = Keyboard::new();
        (0..70).for_each(|_| {
            kb.key(NavKey::Ok);
        });
        assert_eq!(kb.text().len(), 63);
        let mut kb = of(InputKind::Text, "");
        (0..70).for_each(|_| {
            kb.key(NavKey::Ok);
        });
        assert_eq!(kb.text().len(), 70);
    }

    #[test]
    fn back_deletes_then_leaves() {
        let mut kb = Keyboard::new();
        kb.key(NavKey::Ok);
        assert_eq!(kb.key(NavKey::Back), Outcome::Stay);
        assert_eq!(kb.key(NavKey::Back), Outcome::Leave);
    }

    #[test]
    fn symbols_page_and_back_to_letters() {
        let mut kb = of(InputKind::Url, "");
        type_label(&mut kb, "123");
        assert_eq!(focused(&kb), "abc", "the d-pad stays on the mode key");
        assert_eq!(kb.cells().len(), 10 + 10 + 9 + 9 + 4);
        type_label(&mut kb, "@");
        type_label(&mut kb, "?");
        assert_eq!(kb.text(), "@?");
        type_label(&mut kb, "abc");
        type_label(&mut kb, "q");
        assert_eq!(kb.text(), "@?q");
    }

    #[test]
    fn other_text_starts_from_what_is_there_and_may_be_empty() {
        let mut kb = Keyboard::new();
        kb.start(InputKind::Text, 0, Action::Save, "kodi");
        assert_eq!(kb.text(), "kodi");
        assert!(kb.ready());
        let done = kb.cells().len() - 1;
        assert_eq!(kb.cells()[done].label, "Save");
        assert_eq!(kb.key(NavKey::Back), Outcome::Leave, "cancels rather than rubbing out");
        kb.start(InputKind::Text, 0, Action::Save, "");
        assert_eq!(kb.tap(done), Outcome::Done(String::new()));
    }

    #[test]
    fn a_password_is_masked_until_the_eye_is_pressed() {
        let mut kb = Keyboard::new();
        run(&mut kb, &[NavKey::Ok, NavKey::Right, NavKey::Ok]);
        assert_eq!((kb.text(), kb.shown().as_str()), ("gh", "••"));
        assert!(kb.has_eye() && !kb.revealed());
        kb.tap_eye();
        assert_eq!((kb.shown().as_str(), kb.revealed(), kb.eye_focused()), ("gh", true, true));
        kb.tap_eye();
        assert_eq!(kb.shown(), "••");
        let mut other = of(InputKind::Url, "a.b");
        assert_eq!(other.shown(), "a.b", "other text is never masked");
        assert_eq!(other.tap_eye(), Outcome::Stay);
        kb.start(InputKind::Password, 0, Action::Done, "");
        assert!(!kb.revealed(), "masked again for the next one");
    }

    #[test]
    fn the_eye_is_reached_by_up_from_the_far_right_and_toggles_with_ok() {
        let mut kb = Keyboard::new();
        run(&mut kb, &[NavKey::Up, NavKey::Up, NavKey::Up]);
        assert_eq!(focused(&kb), "!", "above the digits is the quick strip, over the column g was in");
        run(&mut kb, &[NavKey::Up]);
        assert_eq!(focused(&kb), "eye", "and above that the eye, the nearest to it");
        kb.key(NavKey::Ok);
        assert!(kb.revealed());
        run(&mut kb, &[NavKey::Down, NavKey::Down]);
        assert_eq!(focused(&kb), "6", "down again keeps the column");
    }

    #[test]
    fn a_scheme_key_replaces_the_one_there_or_goes_first() {
        let mut kb = of(InputKind::Url, "homeassistant.local");
        kb.tap_quick(0);
        assert_eq!(kb.text(), "http://homeassistant.local");
        kb.tap_quick(1);
        assert_eq!(kb.text(), "https://homeassistant.local", "https replaces http");
        kb.tap_quick(1);
        assert_eq!(kb.text(), "https://homeassistant.local");
        kb.tap_quick(0);
        assert_eq!(kb.text(), "http://homeassistant.local");
    }

    #[test]
    fn quick_keys_insert_at_the_end() {
        let mut kb = of(InputKind::Email, "alex.morgan");
        kb.tap_quick(0);
        type_label(&mut kb, "g");
        kb.tap_quick(5);
        assert_eq!(kb.text(), "alex.morgan@ggmail.com");
        let mut kb = of(InputKind::Url, "ha");
        kb.tap_quick(5);
        kb.tap_quick(4);
        assert_eq!(kb.text(), "ha.local:");
        assert_eq!(kb.tap_quick(9), Outcome::Stay);
        assert_eq!(of(InputKind::Text, "").tap_quick(0), Outcome::Stay, "no strip, no quick keys");
    }

    #[test]
    fn the_strip_is_reached_from_the_digits_and_walked_with_left_and_right() {
        let mut kb = of(InputKind::Url, "");
        type_label(&mut kb, "1");
        kb.key(NavKey::Up);
        assert_eq!(focused(&kb), "http://", "the first digit sits under the first quick key");
        run(&mut kb, &[NavKey::Right, NavKey::Right]);
        assert_eq!(focused(&kb), ".");
        kb.key(NavKey::Left);
        kb.key(NavKey::Left);
        kb.key(NavKey::Left);
        assert_eq!(focused(&kb), ".local", "the strip wraps");
        kb.key(NavKey::Ok);
        assert_eq!(kb.text(), "1.local");
        let wide = of(InputKind::Email, "");
        assert_eq!(wide.quick().len(), 8);
    }

    #[test]
    fn the_cells_never_overlap() {
        for kind in ALL {
            for symbols in [false, true] {
                let mut kb = of(kind, "");
                if symbols {
                    type_label(&mut kb, "123");
                }
                let cells = kb.cells();
                for a in &cells {
                    for b in cells.iter().filter(|b| b.row == a.row && !std::ptr::eq(*b, a)) {
                        assert!(a.x + a.w <= b.x || b.x + b.w <= a.x, "{kind:?}: {} and {} overlap", a.label, b.label);
                    }
                }
            }
        }
    }
}
