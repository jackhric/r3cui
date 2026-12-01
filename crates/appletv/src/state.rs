use crate::playing::Playing;
use crate::protocol::Attention;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Link {
    #[default]
    Connecting,
    Up,
    /// The TV did not accept our credentials: run `pair` again.
    NotPaired,
    Down,
}

/// What the TV last told us. Everything but `link` is reset when the connection drops, so a stale "awake" never
/// lingers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TvState {
    pub link: Link,
    /// Unknown until the TV says: some tvOS builds only tell it when it changes.
    pub attention: Option<Attention>,
    pub playing: Option<Playing>,
}

impl TvState {
    pub(crate) fn down(link: Link) -> Self {
        Self { link, ..Self::default() }
    }

    pub fn on(&self) -> Option<bool> {
        self.attention.map(Attention::is_on)
    }
}
