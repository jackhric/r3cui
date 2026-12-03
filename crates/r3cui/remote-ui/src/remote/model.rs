//! Which remote r3cui runs on. The core names it in `UC_MODEL`; on the desktop, where that says `DEV` or nothing,
//! `--model ucr2` lays the app out and keys it as on a Remote Two, and otherwise it is a Remote 3.

use std::sync::OnceLock;

const MODEL_ENV: &str = "UC_MODEL";
/// Slint's linuxkms backend turns its whole picture by this many degrees, read once as the window opens.
const ROTATION_ENV: &str = "SLINT_KMS_ROTATION";

static CURRENT: OnceLock<Model> = OnceLock::new();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Model {
    Remote3,
    /// Its panel lies on its side, 854 by 480, and is turned a quarter to the left; it has the four colour keys where
    /// the Remote 3 has Stop, Record and Menu, and no touch slider.
    RemoteTwo,
}

impl Model {
    pub(crate) const ALL: [Model; 2] = [Self::Remote3, Self::RemoteTwo];

    /// What `UC_MODEL` and `--model` call it.
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::Remote3 => "UCR3",
            Self::RemoteTwo => "UCR2",
        }
    }

    pub(crate) fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.code().eq_ignore_ascii_case(code))
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Remote3 => "Remote 3",
            Self::RemoteTwo => "Remote Two",
        }
    }

    /// The screen as the app lays it out: portrait, in pixels.
    pub(crate) fn screen(self) -> (u32, u32) {
        match self {
            Self::Remote3 => (480, 800),
            Self::RemoteTwo => (480, 854),
        }
    }

    /// How far the picture turns to stand upright on the panel, in `SLINT_KMS_ROTATION`'s degrees.
    pub(crate) fn rotation(self) -> u16 {
        match self {
            Self::Remote3 => 0,
            Self::RemoteTwo => 270,
        }
    }

    pub(crate) fn to_slint(self) -> crate::RemoteModel {
        match self {
            Self::Remote3 => crate::RemoteModel::Remote3,
            Self::RemoteTwo => crate::RemoteModel::RemoteTwo,
        }
    }
}

/// Settles the model once, before the window opens: `--model` wins on the desktop, then `UC_MODEL`. On the remote this
/// also turns the picture, unless `settings.json` already set the rotation.
pub(crate) fn init(flag: Option<&str>) -> Model {
    let model = *CURRENT.get_or_init(|| {
        let flag = flag.and_then(|f| Model::from_code(f).or_else(|| {
            tracing::warn!("--model {f}: not a model, one of {:?}", Model::ALL.map(Model::code));
            None
        }));
        flag.or_else(from_env).unwrap_or(Model::Remote3)
    });
    if cfg!(feature = "device") && std::env::var_os(ROTATION_ENV).is_none() && model.rotation() != 0 {
        std::env::set_var(ROTATION_ENV, model.rotation().to_string());
    }
    tracing::info!("model: {}", model.name());
    model
}

pub(crate) fn get() -> Model {
    *CURRENT.get_or_init(|| from_env().unwrap_or(Model::Remote3))
}

/// The turn the display actually uses, which a touch is turned back by.
#[cfg(feature = "device")]
pub(crate) fn rotation() -> u16 {
    std::env::var(ROTATION_ENV).ok().and_then(|r| r.trim().parse().ok()).unwrap_or(0)
}

/// On a real remote, not the desktop: the core names the model only there.
pub(crate) fn on_remote() -> bool {
    from_env().is_some()
}

fn from_env() -> Option<Model> {
    Model::from_code(&std::env::var(MODEL_ENV).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_round_trip() {
        for m in Model::ALL {
            assert_eq!(Model::from_code(m.code()), Some(m));
        }
        assert_eq!(Model::from_code("ucr2"), Some(Model::RemoteTwo));
        assert_eq!(Model::from_code("DEV"), None);
    }
}
