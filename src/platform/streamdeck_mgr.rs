use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

pub const PLUGIN_FOLDER_NAME: &str = "com.wewill.vban.sdPlugin";

#[derive(Debug, Clone)]
pub struct StreamDeckSoftwareInfo {
    pub name: String,
    pub description: String,
    pub plugins_directory: PathBuf,
    pub is_software_detected: bool,
    pub is_plugin_installed: bool,
    pub installed_version: Option<String>,
}

/// Detects HotSpot/Redragon StreamDock, Elgato Stream Deck, and optional custom plugin path.
pub fn detect_installations(custom_path: Option<&str>) -> Vec<StreamDeckSoftwareInfo> {
    let appdata = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));

    let mut list = Vec::new();

    // 1. HotSpot / Redragon StreamDock
    let hotspot_root = appdata.join("HotSpot").join("StreamDock");
    let hotspot_plugins = hotspot_root.join("plugins");
    let hotspot_target = hotspot_plugins.join(PLUGIN_FOLDER_NAME);
    let hotspot_plugin_exists = hotspot_target.join("manifest.json").exists();
    list.push(StreamDeckSoftwareInfo {
        name: "HotSpot / Redragon StreamDock".to_string(),
        description: "Supported controller for Redragon SS-552, HotSpot, and compatible macro pads.".to_string(),
        plugins_directory: hotspot_plugins,
        is_software_detected: hotspot_root.exists(),
        is_plugin_installed: hotspot_plugin_exists,
        installed_version: hotspot_plugin_exists.then(|| get_plugin_version(&hotspot_target)),
    });

    // 2. Elgato Stream Deck
    let elgato_root = appdata.join("Elgato").join("StreamDeck");
    let elgato_plugins = elgato_root.join("Plugins");
    let elgato_target = elgato_plugins.join(PLUGIN_FOLDER_NAME);
    let elgato_plugin_exists = elgato_target.join("manifest.json").exists();
    list.push(StreamDeckSoftwareInfo {
        name: "Elgato Stream Deck".to_string(),
        description: "Official Elgato Stream Deck software and controllers.".to_string(),
        plugins_directory: elgato_plugins,
        is_software_detected: elgato_root.exists()
            || Path::new(r"C:\Program Files\Elgato\StreamDeck").exists(),
        is_plugin_installed: elgato_plugin_exists,
        installed_version: elgato_plugin_exists.then(|| get_plugin_version(&elgato_target)),
    });

    // 3. Custom path
    if let Some(custom) = custom_path.map(str::trim).filter(|s| !s.is_empty()) {
        let custom_dir = PathBuf::from(custom);
        let nested = custom_dir.join(PLUGIN_FOLDER_NAME);
        let target = if nested.exists() { nested } else { custom_dir.clone() };
        let exists = target.join("manifest.json").exists();
        list.push(StreamDeckSoftwareInfo {
            name: "Custom / Other Compatible Device".to_string(),
            description: format!("Custom plugins directory: {custom}"),
            plugins_directory: custom_dir.clone(),
            is_software_detected: custom_dir.exists(),
            is_plugin_installed: exists,
            installed_version: exists.then(|| get_plugin_version(&target)),
        });
    }

    list
}

/// Searches standard candidate directories for the packaged `com.wewill.vban.sdPlugin` source.
pub fn find_plugin_source_dir() -> Option<PathBuf> {
    find_plugin_source_dir_excluding(None)
}

fn find_plugin_source_dir_excluding(excluded: Option<&Path>) -> Option<PathBuf> {
    let base_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));
    let appdata = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));

    let candidates = [
        base_dir.join("plugin"),
        base_dir.join(PLUGIN_FOLDER_NAME),
        base_dir.join("..").join("plugin"),
        base_dir.join("..").join("..").join("dist").join("plugin"),
        appdata.join("HotSpot").join("StreamDock").join("plugins").join(PLUGIN_FOLDER_NAME),
        appdata.join("Elgato").join("StreamDeck").join("Plugins").join(PLUGIN_FOLDER_NAME),
    ];

    let excluded_canon = excluded.and_then(|p| fs::canonicalize(p).ok());
    candidates.into_iter().find(|p| {
        if !p.join("manifest.json").exists() {
            return false;
        }
        if let Some(ref ex) = excluded_canon {
            if fs::canonicalize(p).ok().as_ref() == Some(ex) {
                return false;
            }
        }
        true
    })
}

/// Reads `"Version"` from `manifest.json` inside `plugin_dir` (defaults to `"1.0.0"`).
pub fn get_plugin_version(plugin_dir: &Path) -> String {
    let manifest = plugin_dir.join("manifest.json");
    if let Ok(json) = fs::read_to_string(manifest) {
        if let Ok(val) = serde_json::from_str::<Value>(&json) {
            if let Some(ver) = val.get("Version").and_then(Value::as_str) {
                return ver.to_string();
            }
        }
    }
    "1.0.0".to_string()
}

/// Installs the plugin into `destination_plugins_dir`, using `.old` rename fallback for locked files.
pub fn install_plugin(destination_plugins_dir: &Path) -> Result<PathBuf, String> {
    let target = resolve_plugin_target(destination_plugins_dir);
    let source = find_plugin_source_dir_excluding(Some(&target)).ok_or_else(|| {
        "Could not locate a separate WeWill VBAN plugin source folder ('plugin' alongside executable or dist\\plugin)."
            .to_string()
    })?;
    install_plugin_from(&source, destination_plugins_dir)
}

fn resolve_plugin_target(destination_plugins_dir: &Path) -> PathBuf {
    if destination_plugins_dir
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case(PLUGIN_FOLDER_NAME))
    {
        destination_plugins_dir.to_path_buf()
    } else {
        destination_plugins_dir.join(PLUGIN_FOLDER_NAME)
    }
}

/// Installs plugin files from `source_dir` into `destination_plugins_dir`.
pub fn install_plugin_from(
    source_dir: &Path,
    destination_plugins_dir: &Path,
) -> Result<PathBuf, String> {
    let target = resolve_plugin_target(destination_plugins_dir);
    if let (Ok(src_c), Ok(dst_c)) = (fs::canonicalize(source_dir), fs::canonicalize(&target)) {
        if src_c == dst_c {
            return Err(
                "Source and destination are the same plugin folder; cannot copy onto itself."
                    .to_string(),
            );
        }
    }

    kill_running_plugin();
    fs::create_dir_all(&target).map_err(|e| format!("Failed to create target dir: {e}"))?;
    copy_dir_with_old_fallback(source_dir, &target)?;
    Ok(target)
}

/// Uninstalls `com.wewill.vban.sdPlugin` from `destination_plugins_dir`.
pub fn uninstall_plugin(destination_plugins_dir: &Path) -> Result<(), String> {
    let target = if destination_plugins_dir
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case(PLUGIN_FOLDER_NAME))
    {
        destination_plugins_dir.to_path_buf()
    } else {
        destination_plugins_dir.join(PLUGIN_FOLDER_NAME)
    };

    if target.exists() {
        kill_running_plugin();
        fs::remove_dir_all(&target).map_err(|e| format!("Uninstall failed: {e}"))?;
    }
    Ok(())
}

#[cfg(windows)]
fn kill_running_plugin() {
    use windows::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, TerminateProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
        PROCESS_TERMINATE,
    };

    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return;
        };
        if snapshot == INVALID_HANDLE_VALUE {
            return;
        }
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let end = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe_name = String::from_utf16_lossy(&entry.szExeFile[..end]);
                if exe_name.eq_ignore_ascii_case("WeWillVbanPlugin.exe") {
                    if let Ok(h) = OpenProcess(
                        PROCESS_TERMINATE | PROCESS_SYNCHRONIZE,
                        false,
                        entry.th32ProcessID,
                    ) {
                        let _ = TerminateProcess(h, 1);
                        let _ = WaitForSingleObject(h, 800);
                        let _ = CloseHandle(h);
                    }
                }
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
    }
}

#[cfg(not(windows))]
fn kill_running_plugin() {}

fn copy_dir_with_old_fallback(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    let entries = fs::read_dir(src).map_err(|e| e.to_string())?;
    for entry in entries.flatten() {
        let path = entry.path();
        let file_name = entry.file_name();
        let name_str = file_name.to_string_lossy();
        if name_str.ends_with(".old") {
            continue;
        }
        let dest_path = dst.join(&file_name);
        if path.is_dir() {
            copy_dir_with_old_fallback(&path, &dest_path)?;
        } else if fs::copy(&path, &dest_path).is_err() {
            // Locked file fallback: rename existing file to `.old` and copy replacement,
            // rolling back if the replacement copy fails.
            let mut old_os = dest_path.as_os_str().to_os_string();
            old_os.push(".old");
            let old_path = PathBuf::from(old_os);
            let _ = fs::remove_file(&old_path);
            let moved = fs::rename(&dest_path, &old_path).is_ok();
            if let Err(e) = fs::copy(&path, &dest_path) {
                if moved {
                    let _ = fs::rename(&old_path, &dest_path);
                }
                return Err(format!("Copy failed for {:?}: {e}", dest_path));
            }
        }
    }
    Ok(())
}
