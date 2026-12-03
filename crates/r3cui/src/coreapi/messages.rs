//! The core's message names, once. Requests and events elsewhere in the crate use these, never the strings.

pub const AUTH: &str = "auth";
pub const AUTHENTICATION: &str = "authentication";
pub const AUTH_REQUIRED: &str = "auth_required";
pub const SUBSCRIBE_EVENTS: &str = "subscribe_events";

pub const VERSION: &str = "version";
pub const SET_UI_INFO: &str = "set_ui_info";
pub const CHECK_SYSTEM_UPDATE: &str = "check_system_update";
pub const UPDATE_SYSTEM: &str = "update_system";
pub const EXECUTE_ENTITY_COMMAND: &str = "execute_entity_command";
pub const GET_VOICE_CONTROL_CFG: &str = "get_voice_control_cfg";
pub const GET_LOCALIZATION_CFG: &str = "get_localization_cfg";
pub const SET_LOCALIZATION_CFG: &str = "set_localization_cfg";
pub const GET_TIMEZONE_NAMES: &str = "get_timezone_names";
pub const GET_INTEGRATION_DRIVER: &str = "get_integration_driver";
pub const SET_VOICE_CONTROL_CFG: &str = "set_voice_control_cfg";
pub const GET_VOICE_ASSISTANTS: &str = "get_voice_assistants";
pub const GET_API_ACCESS: &str = "get_api_access";
pub const SET_API_ACCESS: &str = "set_api_access";
pub const SET_POWER_MODE: &str = "set_power_mode";
pub const GET_POWER_SAVING_CFG: &str = "get_power_saving_cfg";
pub const SET_POWER_SAVING_CFG: &str = "set_power_saving_cfg";
pub const SYSTEM_CMD: &str = "system_cmd";
pub const GET_WIFI_STATUS: &str = "get_wifi_status";
pub const GET_WIFI_SCAN_STATUS: &str = "get_wifi_scan_status";
pub const WIFI_SCAN_START: &str = "wifi_scan_start";
pub const ADD_WIFI_NETWORK: &str = "add_wifi_network";
pub const UPDATE_WIFI_NETWORK: &str = "update_wifi_network";
pub const WIFI_NETWORK_COMMAND: &str = "wifi_network_command";
pub const WIFI_COMMAND: &str = "wifi_command";
pub const DEL_WIFI_NETWORK: &str = "del_wifi_network";
pub const GET_ALL_WIFI_NETWORKS: &str = "get_all_wifi_networks";
pub const GET_NETWORK_CFG: &str = "get_network_cfg";
pub const SET_NETWORK_CFG: &str = "set_network_cfg";

pub const POWER_MODE_CHANGE: &str = "power_mode_change";
pub const BATTERY_STATUS: &str = "battery_status";
pub const WIFI_CHANGE: &str = "wifi_change";
pub const SOFTWARE_UPDATE: &str = "software_update";
pub const ASSISTANT_EVENT: &str = "assistant_event";

/// `cmd`s of `wifi_command` and `wifi_network_command`.
pub mod wifi_cmd {
    pub const DISABLE_ALL_NETWORKS: &str = "DISABLE_ALL_NETWORKS";
    pub const ENABLE_ALL_NETWORKS: &str = "ENABLE_ALL_NETWORKS";
    pub const JOIN: &str = "JOIN";
}

/// `cmd_id`s of a `voice_assistant` entity.
pub const VOICE_START: &str = "voice_start";
pub const VOICE_END: &str = "voice_end";
