//! The window's page, by name.

use slint::ComponentHandle;
use crate::{AppWindow, Nav, Onboard, PageId};

pub(crate) trait Screen {
    fn on_page(&self, page: PageId) -> bool;
    fn go_to(&self, page: PageId, focus: i32);
}

impl Screen for AppWindow {
    fn on_page(&self, page: PageId) -> bool {
        self.global::<Nav>().get_page() == page
    }
    fn go_to(&self, page: PageId, focus: i32) {
        // The tour is more than its page: begun, it takes the keys and lights the keypad.
        if page == PageId::Onboarding {
            return self.global::<Onboard>().invoke_begin();
        }
        self.global::<Nav>().invoke_go(page, focus);
    }
}

/// How `--page` and the `page` step spell a page; the match is exhaustive, so a new page cannot be left out.
pub(crate) fn page_name(page: PageId) -> &'static str {
    match page {
        PageId::Home => "home",
        PageId::Inputs => "inputs",
        PageId::Menu => "menu",
        PageId::Hardware => "hardware",
        PageId::Display => "display",
        PageId::Sound => "sound",
        PageId::Wifi => "wifi",
        PageId::WifiDetails => "wifi-details",
        PageId::WifiConnect => "wifi-connect",
        PageId::WifiNetwork => "wifi-network",
        PageId::WifiForget => "wifi-forget",
        PageId::Keyboard => "keyboard",
        PageId::JoinFailed => "join-failed",
        PageId::Tracks => "tracks",
        PageId::FeedbackLab => "feedback-lab",
        PageId::Integrations => "integrations",
        PageId::System => "system",
        PageId::R3Update => "r3-update",
        PageId::R3Installing => "r3-installing",
        PageId::Uninstall => "uninstall",
        PageId::Reset => "reset",
        PageId::ResetGlobal => "reset-global",
        PageId::FwUpdate => "fw-update",
        PageId::FwInstalling => "fw-installing",
        PageId::WebConfig => "web-config",
        PageId::Configurator => "configurator",
        PageId::Language => "language",
        PageId::PowerChoice => "power-choice",
        PageId::ShareLogs => "share-logs",
        PageId::Statistics => "statistics",
        PageId::Time => "time",
        PageId::TimeRegion => "time-region",
        PageId::TimeZone => "time-zone",
        PageId::SetTime => "set-time",
        PageId::Onboarding => "onboarding",
    }
}

const PAGES: [PageId; 35] = [
    PageId::Home,
    PageId::Inputs,
    PageId::Menu,
    PageId::Hardware,
    PageId::Display,
    PageId::Sound,
    PageId::Wifi,
    PageId::WifiDetails,
    PageId::WifiConnect,
    PageId::WifiNetwork,
    PageId::WifiForget,
    PageId::Keyboard,
    PageId::JoinFailed,
    PageId::Tracks,
    PageId::FeedbackLab,
    PageId::Integrations,
    PageId::System,
    PageId::R3Update,
    PageId::R3Installing,
    PageId::Uninstall,
    PageId::Reset,
    PageId::ResetGlobal,
    PageId::FwUpdate,
    PageId::FwInstalling,
    PageId::WebConfig,
    PageId::Configurator,
    PageId::Language,
    PageId::PowerChoice,
    PageId::ShareLogs,
    PageId::Statistics,
    PageId::Time,
    PageId::TimeRegion,
    PageId::TimeZone,
    PageId::SetTime,
    PageId::Onboarding,
];

pub(crate) fn page_names() -> impl Iterator<Item = &'static str> {
    PAGES.into_iter().map(page_name)
}

pub(crate) fn page_by_name(name: &str) -> Option<PageId> {
    PAGES.into_iter().find(|p| page_name(*p) == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_by_name() {
        assert_eq!(page_by_name("tracks"), Some(PageId::Tracks));
        assert_eq!(page_by_name("feedback-lab"), Some(PageId::FeedbackLab));
        assert_eq!(page_by_name("12"), None);
        for page in PAGES {
            assert_eq!(page_by_name(page_name(page)), Some(page));
        }
    }
}
