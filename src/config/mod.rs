use serde::{de, Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;
use uuid::Uuid;

pub const DEFAULT_TARGET_IP: &str = "127.0.0.1";
pub const DEFAULT_TARGET_PORT: u16 = 6980;
/// Default `formatBit` for `GroupConfig` matching `WeWillVBAN.Models.GroupConfig` (`0x10`).
pub const DEFAULT_GROUP_FORMAT_BIT: u8 = 0x10;
pub const DEFAULT_NETWORK_BINDING: &str = "AutoLAN";
pub const DEFAULT_VOLUME_CURVE: &str = "Quadratic";
pub const DEFAULT_THEME: &str = "System";
pub const DEFAULT_ACCENT_PRESET: &str = "System";
pub const DEFAULT_LANGUAGE: &str = "en";

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("backup file does not exist: {0}")]
    MissingFile(PathBuf),
    #[error("backup file is empty: {0}")]
    EmptyFile(PathBuf),
    #[error("invalid JSON in config file: {0}")]
    InvalidJson(#[from] serde_json::Error),
    #[error("I/O error accessing config file: {0}")]
    Io(#[from] std::io::Error),
}

/// Audio source kind matching `WeWillVBAN.Audio.AudioSourceType` (`0`, `1`, `2`).
/// Serializes as integer `0`/`1`/`2` for 100% compatibility with C# `WeWillVBAN`,
/// and deserializes flexibly from integers (`0`/`1`/`2`) or case-insensitive strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AudioSourceType {
    #[default]
    ProcessLoopback = 0,
    SystemAudio = 1,
    Microphone = 2,
}

impl Serialize for AudioSourceType {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(*self as u8)
    }
}

impl<'de> Deserialize<'de> for AudioSourceType {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> de::Visitor<'de> for Visitor {
            type Value = AudioSourceType;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an AudioSourceType integer (0, 1, 2) or string name")
            }

            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
                match v {
                    0 => Ok(AudioSourceType::ProcessLoopback),
                    1 => Ok(AudioSourceType::SystemAudio),
                    2 => Ok(AudioSourceType::Microphone),
                    _ => Err(E::custom(format!("unknown AudioSourceType integer: {v}"))),
                }
            }

            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
                if v >= 0 {
                    self.visit_u64(v as u64)
                } else {
                    Err(E::custom(format!("invalid AudioSourceType integer: {v}")))
                }
            }

            fn visit_str<E: de::Error>(self, s: &str) -> Result<Self::Value, E> {
                match s.trim().to_ascii_lowercase().as_str() {
                    "0" | "processloopback" | "process_loopback" | "process" => {
                        Ok(AudioSourceType::ProcessLoopback)
                    }
                    "1" | "systemaudio" | "system_audio" | "system" => {
                        Ok(AudioSourceType::SystemAudio)
                    }
                    "2" | "microphone" | "mic" => Ok(AudioSourceType::Microphone),
                    other => Err(E::custom(format!("unknown AudioSourceType string: {other}"))),
                }
            }
        }
        deserializer.deserialize_any(Visitor)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct SourceConfig {
    pub id: String,
    pub name: String,
    pub source_type: AudioSourceType,
    pub process_id: u32,
    pub process_name: String,
    pub device_id: String,
    pub volume: f32,
    pub is_muted: bool,
}

impl Default for SourceConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            source_type: AudioSourceType::ProcessLoopback,
            process_id: 0,
            process_name: String::new(),
            device_id: String::new(),
            volume: 1.0,
            is_muted: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct GroupConfig {
    pub id: String,
    pub name: String,
    pub master_volume: f32,
    pub is_muted: bool,
    pub target_ip: String,
    pub target_port: u16,
    pub stream_name: String,
    pub is_streaming: bool,
    pub format_bit: u8,
    pub sources: Vec<SourceConfig>,
}

impl Default for GroupConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            master_volume: 1.0,
            is_muted: false,
            target_ip: DEFAULT_TARGET_IP.to_string(),
            target_port: DEFAULT_TARGET_PORT,
            stream_name: String::new(),
            is_streaming: true,
            format_bit: DEFAULT_GROUP_FORMAT_BIT,
            sources: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct KeybindItemConfig {
    pub action_id: String,
    pub action_name: String,
    pub key: String,
    pub modifiers: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct AppSettingsConfig {
    pub start_with_windows: bool,
    pub start_minimized_to_tray: bool,
    pub theme: String,
    pub accent_preset: String,
    pub language: String,
    pub enable_stream_deck_integration: bool,
    pub custom_stream_deck_plugins_path: String,
    pub network_adapter_binding: String,
    pub volume_curve: String,
    pub check_updates_on_startup: bool,
    pub groups: Vec<GroupConfig>,
    pub keybinds: Vec<KeybindItemConfig>,
}

impl Default for AppSettingsConfig {
    fn default() -> Self {
        Self {
            start_with_windows: false,
            start_minimized_to_tray: false,
            theme: DEFAULT_THEME.to_string(),
            accent_preset: DEFAULT_ACCENT_PRESET.to_string(),
            language: DEFAULT_LANGUAGE.to_string(),
            enable_stream_deck_integration: true,
            custom_stream_deck_plugins_path: String::new(),
            network_adapter_binding: DEFAULT_NETWORK_BINDING.to_string(),
            volume_curve: DEFAULT_VOLUME_CURVE.to_string(),
            check_updates_on_startup: true,
            groups: vec![GroupConfig {
                id: new_id(),
                name: "Default Audio".to_string(),
                master_volume: 1.0,
                is_muted: false,
                target_ip: DEFAULT_TARGET_IP.to_string(),
                target_port: DEFAULT_TARGET_PORT,
                stream_name: "master".to_string(),
                is_streaming: true,
                format_bit: DEFAULT_GROUP_FORMAT_BIT,
                sources: vec![SourceConfig {
                    id: new_id(),
                    name: "System Audio (Default Output)".to_string(),
                    source_type: AudioSourceType::SystemAudio,
                    process_id: 0,
                    process_name: String::new(),
                    device_id: "default".to_string(),
                    volume: 1.0,
                    is_muted: false,
                }],
            }],
            keybinds: Vec::new(),
        }
    }
}

/// Generates a 32-character lowercase hex UUID matching `Guid.NewGuid().ToString("N")`.
pub fn new_id() -> String {
    Uuid::new_v4().simple().to_string()
}

/// Returns `%APPDATA%\WeWillVBAN`.
pub fn config_folder() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("WeWillVBAN")
}

/// Returns `%APPDATA%\WeWillVBAN\config.json`.
pub fn config_file_path() -> PathBuf {
    config_folder().join("config.json")
}

/// Normalizes JSON object keys recursively so `camelCase`, `PascalCase`, and `snake_case`
/// backups exported by either the C# or Rust app deserialize identically.
fn normalize_key_to_pascal(key: &str) -> String {
    let mut out = String::with_capacity(key.len());
    let mut capitalize_next = true;
    for ch in key.chars() {
        if ch == '_' || ch == '-' {
            capitalize_next = true;
            continue;
        }
        if capitalize_next {
            out.extend(ch.to_uppercase());
            capitalize_next = false;
        } else {
            out.push(ch);
        }
    }
    out
}

fn normalize_value_keys(val: Value) -> Value {
    match val {
        Value::Object(map) => {
            let mut next = Map::with_capacity(map.len());
            for (k, v) in map {
                next.insert(normalize_key_to_pascal(&k), normalize_value_keys(v));
            }
            Value::Object(next)
        }
        Value::Array(arr) => Value::Array(arr.into_iter().map(normalize_value_keys).collect()),
        other => other,
    }
}

/// Parses a config JSON string tolerating UTF-8 BOM, PascalCase/camelCase/snake_case keys,
/// and integer or string `SourceType` values.
pub fn parse_config_str(raw: &str) -> Result<AppSettingsConfig, ConfigError> {
    let trimmed = raw.strip_prefix('\u{FEFF}').unwrap_or(raw).trim();
    if trimmed.is_empty() {
        return Err(ConfigError::EmptyFile(PathBuf::from("<memory>")));
    }
    let val: Value = serde_json::from_str(trimmed)?;
    let normalized = normalize_value_keys(val);
    let cfg: AppSettingsConfig = serde_json::from_value(normalized)?;
    Ok(cfg)
}

/// Backfills missing/blank IDs on all groups and sources.
/// Returns `true` if any ID was generated and the config should be persisted.
pub fn backfill_missing_ids(config: &mut AppSettingsConfig) -> bool {
    let mut changed = false;
    for group in &mut config.groups {
        if group.id.trim().is_empty() {
            group.id = new_id();
            changed = true;
        }
        for source in &mut group.sources {
            if source.id.trim().is_empty() {
                source.id = new_id();
                changed = true;
            }
        }
    }
    changed
}

/// Loads configuration from the default path, falling back to defaults if missing or invalid.
/// Automatically backfills missing group/source IDs and saves if updated.
pub fn load_config() -> AppSettingsConfig {
    let path = config_file_path();
    load_config_from(&path)
}

/// Loads configuration from a specific path with fallback to defaults and ID backfill.
/// Never overwrites an existing unparseable file so user data is never silently lost.
pub fn load_config_from(path: &Path) -> AppSettingsConfig {
    match fs::read_to_string(path) {
        Ok(json) if !json.trim().is_empty() => match parse_config_str(&json) {
            Ok(mut cfg) => {
                if backfill_missing_ids(&mut cfg) {
                    let _ = save_config_to(&cfg, path);
                }
                cfg
            }
            Err(_) => AppSettingsConfig::default(),
        },
        _ => AppSettingsConfig::default(),
    }
}

/// Saves configuration as pretty-printed C#-compatible PascalCase JSON to the default path.
pub fn save_config(config: &AppSettingsConfig) -> Result<(), ConfigError> {
    save_config_to(config, &config_file_path())
}

/// Saves configuration as pretty-printed JSON to `path`, creating parent directories if needed.
pub fn save_config_to(config: &AppSettingsConfig, path: &Path) -> Result<(), ConfigError> {
    if let Some(dir) = path.parent() {
        if !dir.as_os_str().is_empty() && !dir.exists() {
            fs::create_dir_all(dir)?;
        }
    }
    let json = serde_json::to_string_pretty(config)?;
    fs::write(path, json)?;
    Ok(())
}

/// Exports configuration to an arbitrary backup JSON path.
pub fn export_config(config: &AppSettingsConfig, destination: &Path) -> Result<(), ConfigError> {
    save_config_to(config, destination)
}

/// Imports configuration from `source_path` into the live config path.
/// Copies any existing live config to `<live>.pre-import.bak` before overwriting.
pub fn import_config(source_path: &Path) -> Result<AppSettingsConfig, ConfigError> {
    import_config_into(source_path, &config_file_path())
}

/// Imports configuration from `source_path` into `live_path`, saving a `.pre-import.bak` backup.
pub fn import_config_into(
    source_path: &Path,
    live_path: &Path,
) -> Result<AppSettingsConfig, ConfigError> {
    if !source_path.exists() {
        return Err(ConfigError::MissingFile(source_path.to_path_buf()));
    }

    let json = fs::read_to_string(source_path)?;
    if json.strip_prefix('\u{FEFF}').unwrap_or(&json).trim().is_empty() {
        return Err(ConfigError::EmptyFile(source_path.to_path_buf()));
    }

    let mut cfg = parse_config_str(&json)?;
    backfill_missing_ids(&mut cfg);

    // Save safety backup of previous live config before overwriting.
    if live_path.exists() {
        if let Some(dir) = live_path.parent() {
            if !dir.as_os_str().is_empty() {
                let _ = fs::create_dir_all(dir);
            }
        }
        let backup_path = pre_import_backup_path(live_path);
        let _ = fs::copy(live_path, backup_path);
    }

    save_config_to(&cfg, live_path)?;
    Ok(cfg)
}

/// Returns the `.pre-import.bak` safety backup path for a given config file path.
pub fn pre_import_backup_path(live_path: &Path) -> PathBuf {
    let mut os = live_path.as_os_str().to_os_string();
    os.push(".pre-import.bak");
    PathBuf::from(os)
}
