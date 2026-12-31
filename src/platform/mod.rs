pub mod hotkeys;
pub mod logging;
pub mod startup;
pub mod streamdeck_mgr;
pub mod updater;

pub use hotkeys::{
    default_keybinds, HotkeyService, KeyModifiers, RegisteredHotkey, MOD_ALT, MOD_CONTROL,
    MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
};
pub use logging::{log_message, rotate_or_cleanup_log, LogGuard, MAX_LOG_BYTES, OLD_LOG_RETENTION_DAYS};
pub use startup::{is_startup_enabled, set_startup};
pub use streamdeck_mgr::{
    detect_installations, find_plugin_source_dir, get_plugin_version, install_plugin,
    uninstall_plugin, StreamDeckSoftwareInfo, PLUGIN_FOLDER_NAME,
};
pub use updater::{
    check_for_updates, parse_release_version, UpdateCheckResult, UpdateCheckStatus,
    CURRENT_VERSION_TAG, RELEASES_PAGE_URL, REPO_URL,
};
