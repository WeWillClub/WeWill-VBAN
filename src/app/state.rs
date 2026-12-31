use std::collections::{HashMap, HashSet};
use std::net::{Ipv4Addr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, RwLock};

use crate::audio::{
    current_curve, gain_to_slider, parse_curve, set_current_curve, slider_to_gain, AudioSource,
    AudioSourceType, MicrophoneCapture, ProcessAudioSource, SamplesCallback, SystemAudioCapture,
};
use crate::config::{
    backfill_missing_ids, load_config, new_id, save_config, AppSettingsConfig, GroupConfig,
    KeybindItemConfig, SourceConfig, DEFAULT_ACCENT_PRESET, DEFAULT_LANGUAGE,
    DEFAULT_NETWORK_BINDING, DEFAULT_TARGET_IP, DEFAULT_TARGET_PORT, DEFAULT_THEME,
};
use crate::ipc::{AppStatusDto, CaptureResultDto, GroupStatusDto, IpcHost, SourceStatusDto};
use crate::mixer::{AudioMixerGroup, AudioSourceModel};
use crate::network::{
    get_best_physical_lan_ip, resolve_bind_ip, NetworkBandwidthMonitor, NetworkBandwidthSnapshot,
    BINDING_MODE_DEFAULT,
};
use crate::platform::{is_startup_enabled, set_startup, UpdateCheckResult};

/// Central application coordinator equivalent to `WeWillVBAN.ViewModels.MainViewModel`.
pub struct AppState {
    inner: RwLock<AppStateInner>,
    pub show_window_requested: AtomicBool,
    pub window_visible: AtomicBool,
    pub gui_open: AtomicBool,
    pub main_thread_id: AtomicU32,
    pub exit_requested: AtomicBool,
    pub ipc_enabled: Arc<AtomicBool>,
    shutdown_started: AtomicBool,
}

struct AppStateInner {
    pub groups: Vec<Arc<AudioMixerGroup>>,
    pub live_sources: HashMap<String, Arc<dyn AudioSource>>,
    pub selected_group_idx: usize,
    pub focused_source_idx: usize,
    pub theme: String,
    pub accent_preset: String,
    pub language: String,
    pub start_with_windows: bool,
    pub network_adapter_binding: String,
    pub custom_stream_deck_plugins_path: String,
    pub volume_curve: String,
    pub check_updates_on_startup: bool,
    pub keybinds: Vec<KeybindItemConfig>,
    pub local_ip: String,
    pub is_master_muted: bool,
    master_muted_group_ids: HashSet<String>,
    master_muted_source_ids: HashSet<String>,
    bandwidth_monitor: NetworkBandwidthMonitor,
    pub bandwidth_snapshot: NetworkBandwidthSnapshot,
    pub latest_update: Option<UpdateCheckResult>,
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

impl AppState {
    pub fn request_open_gui(&self) {
        self.show_window_requested.store(true, Ordering::Release);
        #[cfg(windows)]
        {
            let tid = self.main_thread_id.load(Ordering::Acquire);
            if tid != 0 {
                use windows::Win32::Foundation::{LPARAM, WPARAM};
                use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_APP};
                unsafe {
                    let _ = PostThreadMessageW(tid, WM_APP + 10, WPARAM(0), LPARAM(0));
                }
            }
        }
    }

    pub fn request_exit(&self) {
        self.exit_requested.store(true, Ordering::Release);
        #[cfg(windows)]
        {
            let tid = self.main_thread_id.load(Ordering::Acquire);
            if tid != 0 {
                use windows::Win32::Foundation::{LPARAM, WPARAM};
                use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT};
                unsafe {
                    let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
                }
            }
        }
    }
}

impl AppState {
    pub fn new() -> Self {
        let cfg = load_config();
        let state = Self {
            inner: RwLock::new(AppStateInner {
                groups: Vec::new(),
                live_sources: HashMap::new(),
                selected_group_idx: 0,
                focused_source_idx: 0,
                theme: if cfg.theme.trim().is_empty() {
                    DEFAULT_THEME.to_string()
                } else {
                    cfg.theme.clone()
                },
                accent_preset: if cfg.accent_preset.trim().is_empty() {
                    DEFAULT_ACCENT_PRESET.to_string()
                } else {
                    cfg.accent_preset.clone()
                },
                language: if cfg.language.trim().is_empty() {
                    DEFAULT_LANGUAGE.to_string()
                } else {
                    cfg.language.clone()
                },
                start_with_windows: is_startup_enabled(),
                network_adapter_binding: if cfg.network_adapter_binding.trim().is_empty() {
                    DEFAULT_NETWORK_BINDING.to_string()
                } else {
                    cfg.network_adapter_binding.clone()
                },
                custom_stream_deck_plugins_path: cfg.custom_stream_deck_plugins_path.clone(),
                volume_curve: cfg.volume_curve.clone(),
                check_updates_on_startup: cfg.check_updates_on_startup,
                keybinds: cfg.keybinds.clone(),
                local_ip: "127.0.0.1".to_string(),
                is_master_muted: false,
                master_muted_group_ids: HashSet::new(),
                master_muted_source_ids: HashSet::new(),
                bandwidth_monitor: NetworkBandwidthMonitor::new(),
                bandwidth_snapshot: NetworkBandwidthSnapshot::default(),
                latest_update: None,
            }),
            show_window_requested: AtomicBool::new(false),
            window_visible: AtomicBool::new(false),
            gui_open: AtomicBool::new(false),
            main_thread_id: AtomicU32::new(0),
            exit_requested: AtomicBool::new(false),
            ipc_enabled: Arc::new(AtomicBool::new(cfg.enable_stream_deck_integration)),
            shutdown_started: AtomicBool::new(false),
        };

        state.apply_config_inner(cfg, true);
        state
    }

    /// Creates a headless instance from an explicit config without spawning capture/mixer threads.
    pub fn from_config_headless(cfg: AppSettingsConfig) -> Self {
        let state = Self {
            inner: RwLock::new(AppStateInner {
                groups: Vec::new(),
                live_sources: HashMap::new(),
                selected_group_idx: 0,
                focused_source_idx: 0,
                theme: if cfg.theme.trim().is_empty() {
                    DEFAULT_THEME.to_string()
                } else {
                    cfg.theme.clone()
                },
                accent_preset: if cfg.accent_preset.trim().is_empty() {
                    DEFAULT_ACCENT_PRESET.to_string()
                } else {
                    cfg.accent_preset.clone()
                },
                language: if cfg.language.trim().is_empty() {
                    DEFAULT_LANGUAGE.to_string()
                } else {
                    cfg.language.clone()
                },
                start_with_windows: cfg.start_with_windows,
                network_adapter_binding: cfg.network_adapter_binding.clone(),
                custom_stream_deck_plugins_path: cfg.custom_stream_deck_plugins_path.clone(),
                volume_curve: cfg.volume_curve.clone(),
                check_updates_on_startup: cfg.check_updates_on_startup,
                keybinds: cfg.keybinds.clone(),
                local_ip: "127.0.0.1".to_string(),
                is_master_muted: false,
                master_muted_group_ids: HashSet::new(),
                master_muted_source_ids: HashSet::new(),
                bandwidth_monitor: NetworkBandwidthMonitor::new(),
                bandwidth_snapshot: NetworkBandwidthSnapshot::default(),
                latest_update: None,
            }),
            show_window_requested: AtomicBool::new(false),
            window_visible: AtomicBool::new(false),
            gui_open: AtomicBool::new(false),
            main_thread_id: AtomicU32::new(0),
            exit_requested: AtomicBool::new(false),
            ipc_enabled: Arc::new(AtomicBool::new(cfg.enable_stream_deck_integration)),
            shutdown_started: AtomicBool::new(false),
        };
        state.apply_config_inner(cfg, false);
        state
    }

    fn apply_config_inner(&self, mut cfg: AppSettingsConfig, start_engines: bool) {
        backfill_missing_ids(&mut cfg);
        let curve = parse_curve(Some(&cfg.volume_curve));
        set_current_curve(curve);

        let Ok(mut inner) = self.inner.write() else {
            return;
        };

        // Stop existing live sources & mixer threads.
        for src in inner.live_sources.values() {
            src.stop();
        }
        inner.live_sources.clear();
        for grp in &inner.groups {
            grp.stop_mixer_engine();
        }
        inner.groups.clear();

        inner.theme = if cfg.theme.trim().is_empty() {
            DEFAULT_THEME.to_string()
        } else {
            cfg.theme
        };
        inner.accent_preset = if cfg.accent_preset.trim().is_empty() {
            DEFAULT_ACCENT_PRESET.to_string()
        } else {
            cfg.accent_preset
        };
        inner.language = if cfg.language.trim().is_empty() {
            DEFAULT_LANGUAGE.to_string()
        } else {
            cfg.language
        };
        inner.network_adapter_binding = if cfg.network_adapter_binding.trim().is_empty() {
            DEFAULT_NETWORK_BINDING.to_string()
        } else {
            cfg.network_adapter_binding
        };
        inner.custom_stream_deck_plugins_path = cfg.custom_stream_deck_plugins_path;
        inner.volume_curve = curve.as_str().to_string();
        inner.check_updates_on_startup = cfg.check_updates_on_startup;
        inner.keybinds = cfg.keybinds;
        self.ipc_enabled
            .store(cfg.enable_stream_deck_integration, Ordering::Relaxed);

        let bind_ip = resolve_bind_ip(&inner.network_adapter_binding, None);

        for gc in cfg.groups {
            let group = Arc::new(AudioMixerGroup::with_options(
                Some(gc.id),
                gc.name,
                gc.target_ip,
                gc.target_port,
                gc.stream_name,
                gc.format_bit,
                bind_ip.clone(),
                start_engines,
            ));
            group.set_master_volume(gc.master_volume);
            group.set_muted(gc.is_muted);
            group.set_streaming(gc.is_streaming);

            for sc in gc.sources {
                let model = Arc::new(AudioSourceModel::new(
                    Some(sc.id.clone()),
                    sc.name.clone(),
                    sc.source_type,
                    sc.process_id,
                    sc.device_id.clone(),
                    sc.volume,
                    sc.is_muted,
                ));

                if start_engines {
                    if let Some(live) = create_live_source(&sc, Arc::clone(&model)) {
                        model.set_live_source(Some(Arc::clone(&live)));
                        live.start();
                        inner.live_sources.insert(model.id.clone(), live);
                    }
                }
                group.add_source(model);
            }

            inner.groups.push(group);
        }

        if inner.groups.is_empty() {
            let default_group = Arc::new(AudioMixerGroup::with_options(
                Some(new_id()),
                "Default Audio",
                DEFAULT_TARGET_IP,
                DEFAULT_TARGET_PORT,
                "master",
                0x10,
                bind_ip,
                start_engines,
            ));
            inner.groups.push(default_group);
        }

        inner.selected_group_idx = 0;
        let target_hint = inner.groups.first().map(|g| g.target_ip());
        inner.local_ip = detect_local_ip(target_hint.as_deref(), Some(&inner.network_adapter_binding));
    }

    pub fn apply_imported_config(&self, cfg: AppSettingsConfig) {
        self.apply_config_inner(cfg, true);
        self.save_configuration();
    }

    pub fn build_config_snapshot(&self) -> AppSettingsConfig {
        let Ok(inner) = self.inner.read() else {
            return AppSettingsConfig::default();
        };

        let groups = inner
            .groups
            .iter()
            .map(|g| GroupConfig {
                id: g.id.clone(),
                name: g.name(),
                master_volume: g.master_volume(),
                is_muted: g.is_muted(),
                target_ip: g.target_ip(),
                target_port: g.target_port(),
                stream_name: g.stream_name(),
                is_streaming: g.is_streaming(),
                format_bit: g.format_bit(),
                sources: g
                    .sources()
                    .into_iter()
                    .map(|s| SourceConfig {
                        id: s.id.clone(),
                        name: s.name(),
                        source_type: s.source_type,
                        process_id: s.process_id,
                        process_name: s.name(),
                        device_id: s.device_id(),
                        volume: s.volume(),
                        is_muted: s.is_muted(),
                    })
                    .collect(),
            })
            .collect();

        AppSettingsConfig {
            start_with_windows: inner.start_with_windows,
            start_minimized_to_tray: false,
            theme: inner.theme.clone(),
            accent_preset: inner.accent_preset.clone(),
            language: inner.language.clone(),
            enable_stream_deck_integration: self.ipc_enabled.load(Ordering::Relaxed),
            custom_stream_deck_plugins_path: inner.custom_stream_deck_plugins_path.clone(),
            network_adapter_binding: inner.network_adapter_binding.clone(),
            volume_curve: inner.volume_curve.clone(),
            check_updates_on_startup: inner.check_updates_on_startup,
            groups,
            keybinds: inner.keybinds.clone(),
        }
    }

    pub fn save_configuration(&self) {
        let snap = self.build_config_snapshot();
        let _ = save_config(&snap);
    }

    pub fn groups(&self) -> Vec<Arc<AudioMixerGroup>> {
        self.inner
            .read()
            .map(|i| i.groups.clone())
            .unwrap_or_default()
    }

    pub fn selected_group_idx(&self) -> usize {
        self.inner.read().map(|i| i.selected_group_idx).unwrap_or(0)
    }

    pub fn set_selected_group_idx(&self, idx: usize) {
        if let Ok(mut inner) = self.inner.write() {
            if idx < inner.groups.len() {
                inner.selected_group_idx = idx;
                let hint = inner.groups[idx].target_ip();
                inner.local_ip =
                    detect_local_ip(Some(&hint), Some(&inner.network_adapter_binding));
            }
        }
    }

    pub fn add_new_group(&self) {
        if let Ok(mut inner) = self.inner.write() {
            let idx = inner.groups.len() + 1;
            let bind_ip = resolve_bind_ip(&inner.network_adapter_binding, None);
            let group = Arc::new(AudioMixerGroup::with_options(
                Some(new_id()),
                format!("Group {idx}"),
                DEFAULT_TARGET_IP,
                DEFAULT_TARGET_PORT,
                format!("stream{idx}"),
                0x10,
                bind_ip,
                true,
            ));
            inner.groups.push(group);
            inner.selected_group_idx = inner.groups.len() - 1;
        }
        self.save_configuration();
    }

    pub fn remove_group(&self, idx: usize) {
        if let Ok(mut inner) = self.inner.write() {
            if idx < inner.groups.len() {
                let removed = inner.groups.remove(idx);
                for s in removed.sources() {
                    if let Some(live) = inner.live_sources.remove(&s.id) {
                        live.stop();
                    }
                }
                removed.stop_mixer_engine();
                if inner.selected_group_idx >= inner.groups.len() && !inner.groups.is_empty() {
                    inner.selected_group_idx = inner.groups.len() - 1;
                }
            }
        }
        self.save_configuration();
    }

    pub fn add_source_to_group(
        &self,
        group_idx: usize,
        source_type: AudioSourceType,
        name: String,
        process_id: u32,
        device_id: String,
    ) -> Option<String> {
        let model = Arc::new(AudioSourceModel::new(
            None,
            name.clone(),
            source_type,
            process_id,
            device_id.clone(),
            1.0,
            false,
        ));
        let sc = SourceConfig {
            id: model.id.clone(),
            name,
            source_type,
            process_id,
            process_name: model.name(),
            device_id,
            volume: 1.0,
            is_muted: false,
        };

        let created_id = model.id.clone();
        if let Ok(mut inner) = self.inner.write() {
            let group = inner.groups.get(group_idx).cloned()?;
            if let Some(live) = create_live_source(&sc, Arc::clone(&model)) {
                model.set_live_source(Some(Arc::clone(&live)));
                live.start();
                inner.live_sources.insert(model.id.clone(), live);
            }
            group.add_source(model);
        } else {
            return None;
        }

        self.save_configuration();
        Some(created_id)
    }

    pub fn remove_source_from_group(&self, group_idx: usize, source_id: &str) {
        if let Ok(mut inner) = self.inner.write() {
            if let Some(group) = inner.groups.get(group_idx) {
                group.remove_source_by_id(source_id);
            }
            if let Some(live) = inner.live_sources.remove(source_id) {
                live.stop();
            }
        }
        self.save_configuration();
    }

    /// Switches volume curve mode while preserving audible loudness on all live sliders.
    pub fn set_volume_curve(&self, curve_name: &str) {
        let new_mode = parse_curve(Some(curve_name));
        let old_mode = current_curve();
        if old_mode == new_mode {
            return;
        }

        set_current_curve(new_mode);
        if let Ok(mut inner) = self.inner.write() {
            inner.volume_curve = new_mode.as_str().to_string();
            for g in &inner.groups {
                let g_gain = slider_to_gain(g.master_volume(), old_mode);
                g.set_master_volume(gain_to_slider(g_gain, new_mode));
                for s in g.sources() {
                    let s_gain = slider_to_gain(s.volume(), old_mode);
                    s.set_volume(gain_to_slider(s_gain, new_mode));
                    s.apply_effective_gain();
                }
            }
        }
        self.save_configuration();
    }

    pub fn volume_curve(&self) -> String {
        self.inner
            .read()
            .map(|i| i.volume_curve.clone())
            .unwrap_or_else(|_| "Quadratic".to_string())
    }

    pub fn theme(&self) -> String {
        self.inner
            .read()
            .map(|i| i.theme.clone())
            .unwrap_or_else(|_| DEFAULT_THEME.to_string())
    }

    pub fn set_theme(&self, theme: &str) {
        if let Ok(mut inner) = self.inner.write() {
            inner.theme = theme.to_string();
        }
        self.save_configuration();
    }

    pub fn accent_preset(&self) -> String {
        self.inner
            .read()
            .map(|i| i.accent_preset.clone())
            .unwrap_or_else(|_| DEFAULT_ACCENT_PRESET.to_string())
    }

    pub fn set_accent_preset(&self, preset: &str) {
        if let Ok(mut inner) = self.inner.write() {
            inner.accent_preset = preset.to_string();
        }
        self.save_configuration();
    }

    pub fn language(&self) -> String {
        self.inner
            .read()
            .map(|i| i.language.clone())
            .unwrap_or_else(|_| DEFAULT_LANGUAGE.to_string())
    }

    pub fn set_language(&self, lang: &str) {
        if let Ok(mut inner) = self.inner.write() {
            inner.language = lang.to_string();
        }
        self.save_configuration();
    }

    pub fn start_with_windows(&self) -> bool {
        self.inner
            .read()
            .map(|i| i.start_with_windows)
            .unwrap_or(false)
    }

    pub fn set_start_with_windows(&self, enable: bool) {
        set_startup(enable);
        if let Ok(mut inner) = self.inner.write() {
            inner.start_with_windows = enable;
        }
        self.save_configuration();
    }

    pub fn network_adapter_binding(&self) -> String {
        self.inner
            .read()
            .map(|i| i.network_adapter_binding.clone())
            .unwrap_or_else(|_| DEFAULT_NETWORK_BINDING.to_string())
    }

    pub fn set_network_adapter_binding(&self, mode: &str) {
        if let Ok(mut inner) = self.inner.write() {
            inner.network_adapter_binding = mode.to_string();
            let resolved = resolve_bind_ip(mode, None);
            for g in &inner.groups {
                g.update_local_bind_ip(resolved.clone());
            }
            let hint = inner
                .groups
                .get(inner.selected_group_idx)
                .map(|g| g.target_ip());
            inner.local_ip = detect_local_ip(hint.as_deref(), Some(mode));
        }
        self.save_configuration();
    }

    pub fn custom_stream_deck_plugins_path(&self) -> String {
        self.inner
            .read()
            .map(|i| i.custom_stream_deck_plugins_path.clone())
            .unwrap_or_default()
    }

    pub fn set_custom_stream_deck_plugins_path(&self, path: &str) {
        if let Ok(mut inner) = self.inner.write() {
            inner.custom_stream_deck_plugins_path = path.to_string();
        }
        self.save_configuration();
    }

    pub fn check_updates_on_startup(&self) -> bool {
        self.inner
            .read()
            .map(|i| i.check_updates_on_startup)
            .unwrap_or(true)
    }

    pub fn set_check_updates_on_startup(&self, enable: bool) {
        if let Ok(mut inner) = self.inner.write() {
            inner.check_updates_on_startup = enable;
        }
        self.save_configuration();
    }

    pub fn latest_update(&self) -> Option<UpdateCheckResult> {
        self.inner.read().ok().and_then(|i| i.latest_update.clone())
    }

    pub fn set_latest_update(&self, result: UpdateCheckResult) {
        if let Ok(mut inner) = self.inner.write() {
            inner.latest_update = Some(result);
        }
    }

    pub fn local_ip(&self) -> String {
        self.inner
            .read()
            .map(|i| i.local_ip.clone())
            .unwrap_or_else(|_| "127.0.0.1".to_string())
    }

    pub fn is_master_muted(&self) -> bool {
        self.inner
            .read()
            .map(|i| i.is_master_muted)
            .unwrap_or(false)
    }

    pub fn notify_manual_mute_changed(&self, group_id: Option<&str>, source_id: Option<&str>) {
        if let Ok(mut inner) = self.inner.write() {
            if let Some(gid) = group_id {
                inner.master_muted_group_ids.remove(gid);
            }
            if let Some(sid) = source_id {
                inner.master_muted_source_ids.remove(sid);
            }
        }
    }

    pub fn keybinds(&self) -> Vec<KeybindItemConfig> {
        self.inner
            .read()
            .map(|i| i.keybinds.clone())
            .unwrap_or_default()
    }

    pub fn set_keybinds(&self, keybinds: Vec<KeybindItemConfig>) {
        if let Ok(mut inner) = self.inner.write() {
            inner.keybinds = keybinds;
        }
        self.save_configuration();
    }

    /// Returns merged keybinds (saved overrides on top of defaults for current groups/sources).
    pub fn effective_keybinds(&self) -> Vec<KeybindItemConfig> {
        let (group_ids, source_ids, saved) = match self.inner.read() {
            Ok(inner) => {
                let gids: Vec<String> = inner.groups.iter().map(|g| g.id.clone()).collect();
                let sids: Vec<String> = inner
                    .groups
                    .iter()
                    .flat_map(|g| g.sources().into_iter().map(|s| s.id.clone()))
                    .collect();
                (gids, sids, inner.keybinds.clone())
            }
            Err(_) => return Vec::new(),
        };

        let saved_map: HashMap<String, KeybindItemConfig> = saved
            .into_iter()
            .map(|k| (k.action_id.clone(), k))
            .collect();

        let mut rows = crate::platform::default_keybinds(&group_ids, &source_ids);
        for row in &mut rows {
            if let Some(s) = saved_map.get(&row.action_id) {
                row.key = s.key.clone();
                row.modifiers = s.modifiers;
                if !s.action_name.trim().is_empty() {
                    row.action_name = s.action_name.clone();
                }
            }
        }
        rows
    }

    /// Dispatches a global hotkey `action_id` into the corresponding `AppState` action.
    pub fn dispatch_hotkey_action(&self, action_id: &str) {
        if action_id == "master_mute" {
            self.toggle_master_mute();
        } else if action_id == "focused_mute" {
            self.toggle_focused_mute();
        } else if action_id == "focus_next" {
            self.cycle_focus(1);
        } else if action_id == "focus_prev" {
            self.cycle_focus(-1);
        } else if let Some(group_id) = action_id.strip_prefix("group_") {
            self.toggle_group_mute(group_id, "");
        } else if let Some(source_id) = action_id.strip_prefix("source_") {
            self.toggle_source_mute(source_id, "");
        }
    }

    pub fn tick_meters(&self) {
        let groups = self.groups();
        for g in &groups {
            g.decay_meters(0.88);
        }
    }

    pub fn tick_bandwidth(&self) {
        if let Ok(mut inner) = self.inner.write() {
            let vban_kbps: f64 = inner
                .groups
                .iter()
                .filter(|g| g.is_streaming())
                .map(|g| g.bitrate_kbps())
                .sum();
            let ip = inner.local_ip.clone();
            inner.bandwidth_snapshot = inner.bandwidth_monitor.update(Some(&ip), vban_kbps);
        }
    }

    pub fn bandwidth_snapshot(&self) -> NetworkBandwidthSnapshot {
        self.inner
            .read()
            .map(|i| i.bandwidth_snapshot.clone())
            .unwrap_or_default()
    }

    pub fn shutdown(&self) {
        if self.shutdown_started.swap(true, Ordering::AcqRel) {
            return;
        }
        self.save_configuration();
        let (sources, groups) = match self.inner.write() {
            Ok(mut inner) => {
                let sources: Vec<Arc<dyn AudioSource>> =
                    inner.live_sources.drain().map(|(_, s)| s).collect();
                let groups: Vec<Arc<AudioMixerGroup>> = inner.groups.clone();
                (sources, groups)
            }
            Err(_) => return,
        };
        let src_count = sources.len();
        let grp_count = groups.len();
        crate::platform::log_message(&format!(
            "shutdown: stopping {src_count} source(s) and {grp_count} group(s) in parallel..."
        ));

        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("WeWillVBAN-Shutdown".to_string())
            .spawn(move || {
                let mut handles = Vec::with_capacity(src_count + grp_count);
                for src in sources {
                    if let Ok(h) = std::thread::Builder::new().spawn(move || src.stop()) {
                        handles.push(h);
                    }
                }
                for grp in groups {
                    if let Ok(h) =
                        std::thread::Builder::new().spawn(move || grp.stop_mixer_engine())
                    {
                        handles.push(h);
                    }
                }
                for h in handles {
                    let _ = h.join();
                }
                let _ = tx.send(());
            })
            .ok();

        match rx.recv_timeout(std::time::Duration::from_millis(600)) {
            Ok(()) => {
                crate::platform::log_message("shutdown: all sources and groups stopped cleanly.");
            }
            Err(_) => {
                crate::platform::log_message(
                    "shutdown: timed out waiting for audio driver stop (600ms); continuing exit.",
                );
            }
        }
    }
}

fn create_live_source(
    sc: &SourceConfig,
    model: Arc<AudioSourceModel>,
) -> Option<Arc<dyn AudioSource>> {
    let source: Arc<dyn AudioSource> = match sc.source_type {
        AudioSourceType::SystemAudio => {
            let dev = (!sc.device_id.trim().is_empty() && sc.device_id != "default")
                .then(|| sc.device_id.clone());
            let name = (!sc.name.trim().is_empty()).then(|| sc.name.clone());
            Arc::new(SystemAudioCapture::with_device(dev, name))
        }
        AudioSourceType::Microphone => {
            let dev = (!sc.device_id.trim().is_empty() && sc.device_id != "default")
                .then(|| sc.device_id.clone());
            let name = (!sc.name.trim().is_empty()).then(|| sc.name.clone());
            Arc::new(MicrophoneCapture::new(dev, name))
        }
        AudioSourceType::ProcessLoopback => {
            if sc.process_id == 0 && sc.process_name.trim().is_empty() {
                return None;
            }
            Arc::new(ProcessAudioSource::new(sc.process_id, &sc.process_name))
        }
    };

    source.set_volume(slider_to_gain(sc.volume, current_curve()));
    source.set_muted(sc.is_muted);

    let cb: SamplesCallback = Arc::new(move |samples, _frames, peak, rms| {
        model.push_samples(samples, peak, rms);
    });
    source.set_samples_callback(cb);
    Some(source)
}

impl IpcHost for AppState {
    fn get_status(&self) -> AppStatusDto {
        let Ok(inner) = self.inner.read() else {
            return AppStatusDto::empty(env!("CARGO_PKG_VERSION"), "Quadratic");
        };

        let mut flat: Vec<Arc<AudioSourceModel>> = Vec::new();
        let groups: Vec<GroupStatusDto> = inner
            .groups
            .iter()
            .map(|g| {
                let srcs = g.sources();
                let source_dtos = srcs
                    .iter()
                    .map(|s| {
                        flat.push(Arc::clone(s));
                        SourceStatusDto {
                            id: s.id.clone(),
                            name: s.name(),
                            volume: s.volume(),
                            volume_percent: s.volume_percent(),
                            is_muted: s.is_muted(),
                            peak: s.peak_level(),
                            peak_meter: s.peak_meter_level(),
                            peak_db: s.peak_db(),
                            status: s.status_text(),
                        }
                    })
                    .collect();

                GroupStatusDto {
                    id: g.id.clone(),
                    name: g.name(),
                    master_volume: g.master_volume(),
                    volume_percent: g.master_volume_percent(),
                    is_muted: g.is_muted(),
                    peak: g.peak_level(),
                    peak_meter: g.peak_meter_level(),
                    peak_db: g.peak_db(),
                    rms: g.rms_level(),
                    target_ip: g.target_ip(),
                    target_port: g.target_port(),
                    stream_name: g.stream_name(),
                    sources: source_dtos,
                }
            })
            .collect();

        let focused_source = flat.get(inner.focused_source_idx).map(|s| SourceStatusDto {
            id: s.id.clone(),
            name: s.name(),
            volume: s.volume(),
            volume_percent: s.volume_percent(),
            is_muted: s.is_muted(),
            peak: s.peak_level(),
            peak_meter: s.peak_meter_level(),
            peak_db: s.peak_db(),
            status: s.status_text(),
        });

        AppStatusDto {
            msg_type: "status".to_string(),
            app: "WeWillVBAN".to_string(),
            version: "1.0.0".to_string(),
            volume_curve: inner.volume_curve.clone(),
            is_master_muted: inner.is_master_muted,
            focused_index: inner.focused_source_idx as i32,
            focused_source,
            groups,
        }
    }

    fn show_window(&self) {
        self.request_open_gui();
    }

    fn toggle_group_mute(&self, group_id: &str, group_name: &str) -> bool {
        let Ok(mut inner) = self.inner.write() else {
            return false;
        };
        let group = inner
            .groups
            .iter()
            .find(|g| {
                (!group_id.is_empty() && g.id.eq_ignore_ascii_case(group_id))
                    || (!group_name.is_empty() && g.name().eq_ignore_ascii_case(group_name))
            })
            .or_else(|| inner.groups.first())
            .cloned();
        if let Some(g) = group {
            g.set_muted(!g.is_muted());
            inner.master_muted_group_ids.remove(&g.id);
            true
        } else {
            false
        }
    }

    fn set_group_volume(
        &self,
        group_id: &str,
        group_name: &str,
        absolute: Option<f32>,
        delta: Option<f32>,
    ) -> bool {
        let Ok(inner) = self.inner.read() else {
            return false;
        };
        let group = inner
            .groups
            .iter()
            .find(|g| {
                (!group_id.is_empty() && g.id.eq_ignore_ascii_case(group_id))
                    || (!group_name.is_empty() && g.name().eq_ignore_ascii_case(group_name))
            })
            .or_else(|| inner.groups.first());
        if let Some(g) = group {
            if let Some(v) = absolute {
                g.set_master_volume(v);
            } else if let Some(d) = delta {
                g.set_master_volume((g.master_volume() + d).clamp(0.0, 1.0));
            }
            true
        } else {
            false
        }
    }

    fn toggle_source_mute(&self, source_id: &str, source_name: &str) -> bool {
        let Ok(mut inner) = self.inner.write() else {
            return false;
        };
        let target = find_source_in_groups(&inner.groups, source_id, source_name)
            .or_else(|| inner.groups.first().and_then(|g| g.sources().into_iter().next()));
        if let Some(s) = target {
            s.set_muted(!s.is_muted());
            inner.master_muted_source_ids.remove(&s.id);
            true
        } else {
            false
        }
    }

    fn set_source_volume(
        &self,
        source_id: &str,
        source_name: &str,
        absolute: Option<f32>,
        delta: Option<f32>,
    ) -> bool {
        let Ok(inner) = self.inner.read() else {
            return false;
        };
        let target = find_source_in_groups(&inner.groups, source_id, source_name)
            .or_else(|| inner.groups.first().and_then(|g| g.sources().into_iter().next()));
        if let Some(s) = target {
            if let Some(v) = absolute {
                s.set_volume(v);
            } else if let Some(d) = delta {
                s.set_volume((s.volume() + d).clamp(0.0, 1.0));
            }
            true
        } else {
            false
        }
    }

    fn cycle_focus(&self, delta: i32) {
        let Ok(mut inner) = self.inner.write() else {
            return;
        };
        let total: usize = inner.groups.iter().map(|g| g.sources().len()).sum();
        if total == 0 {
            inner.focused_source_idx = 0;
            return;
        }
        let next = (inner.focused_source_idx as i32 + delta).rem_euclid(total as i32);
        inner.focused_source_idx = next as usize;
    }

    fn toggle_focused_mute(&self) {
        let Ok(mut inner) = self.inner.write() else {
            return;
        };
        let flat = flatten_sources(&inner.groups);
        if let Some(s) = flat.get(inner.focused_source_idx) {
            s.set_muted(!s.is_muted());
            inner.master_muted_source_ids.remove(&s.id);
        }
    }

    fn adjust_focused_volume(&self, delta: f32) {
        let Ok(inner) = self.inner.read() else {
            return;
        };
        let flat = flatten_sources(&inner.groups);
        if let Some(s) = flat.get(inner.focused_source_idx) {
            s.set_volume((s.volume() + delta).clamp(0.0, 1.0));
        }
    }

    fn toggle_master_mute(&self) {
        let Ok(mut inner) = self.inner.write() else {
            return;
        };
        if inner.is_master_muted {
            let group_ids = std::mem::take(&mut inner.master_muted_group_ids);
            let source_ids = std::mem::take(&mut inner.master_muted_source_ids);
            for g in &inner.groups {
                if group_ids.contains(&g.id) {
                    g.set_muted(false);
                }
                for s in g.sources() {
                    if source_ids.contains(&s.id) {
                        s.set_muted(false);
                    }
                }
            }
            inner.is_master_muted = false;
        } else {
            inner.master_muted_group_ids.clear();
            inner.master_muted_source_ids.clear();
            let mut muted_groups = HashSet::new();
            let mut muted_sources = HashSet::new();
            for g in &inner.groups {
                if !g.is_muted() {
                    muted_groups.insert(g.id.clone());
                    g.set_muted(true);
                }
                for s in g.sources() {
                    if !s.is_muted() {
                        muted_sources.insert(s.id.clone());
                        s.set_muted(true);
                    }
                }
            }
            inner.master_muted_group_ids = muted_groups;
            inner.master_muted_source_ids = muted_sources;
            inner.is_master_muted = true;
        }
    }

    fn add_process_source(
        &self,
        group_id: &str,
        group_name: &str,
        process_name: &str,
        process_id: u32,
        context: String,
    ) -> CaptureResultDto {
        if process_id == 0 && process_name.trim().is_empty() {
            return CaptureResultDto::err(context, "Group or process missing");
        }
        let target_idx = self.inner.read().ok().and_then(|inner| {
            inner
                .groups
                .iter()
                .position(|g| {
                    (!group_id.is_empty() && g.id.eq_ignore_ascii_case(group_id))
                        || (!group_name.is_empty() && g.name().eq_ignore_ascii_case(group_name))
                })
                .or(if inner.groups.is_empty() { None } else { Some(0) })
        });
        let Some(idx) = target_idx else {
            return CaptureResultDto::err(context, "Group or process missing");
        };
        let (gid, gname, existing_match) = self
            .inner
            .read()
            .ok()
            .and_then(|i| {
                let g = i.groups.get(idx)?;
                let existing = g.sources().into_iter().find(|s| {
                    s.source_type == AudioSourceType::ProcessLoopback
                        && ((process_id > 0 && s.process_id == process_id)
                            || (!process_name.is_empty()
                                && s.name().eq_ignore_ascii_case(process_name)))
                });
                Some((
                    g.id.clone(),
                    g.name(),
                    existing.map(|s| (s.id.clone(), s.name())),
                ))
            })
            .unwrap_or_default();

        if let Some((sid, sname)) = existing_match {
            return CaptureResultDto::ok("added", context, gid, gname, sid, sname);
        }

        match self.add_source_to_group(
            idx,
            AudioSourceType::ProcessLoopback,
            process_name.to_string(),
            process_id,
            String::new(),
        ) {
            Some(sid) => CaptureResultDto::ok("added", context, gid, gname, sid, process_name.to_string()),
            None => CaptureResultDto::err(context, "Failed to add process source"),
        }
    }

    fn remove_source(
        &self,
        group_id: &str,
        source_id: &str,
        process_name: &str,
        context: String,
    ) -> CaptureResultDto {
        let mut removed = None;
        if let Ok(mut inner) = self.inner.write() {
            let mut found_id: Option<String> = None;
            for g in &inner.groups {
                if !group_id.is_empty() && !g.id.eq_ignore_ascii_case(group_id) {
                    continue;
                }
                let sources = g.sources();
                let matched = if !source_id.is_empty() {
                    sources
                        .iter()
                        .find(|s| s.id.eq_ignore_ascii_case(source_id))
                        .cloned()
                } else {
                    None
                }
                .or_else(|| {
                    if !process_name.is_empty() {
                        sources
                            .into_iter()
                            .find(|s| s.name().eq_ignore_ascii_case(process_name))
                    } else {
                        None
                    }
                });
                if let Some(m) = matched {
                    g.remove_source_by_id(&m.id);
                    found_id = Some(m.id.clone());
                    removed = Some((g.id.clone(), g.name(), m.id.clone(), m.name()));
                    break;
                }
            }
            if let Some(sid) = found_id {
                if let Some(live) = inner.live_sources.remove(&sid) {
                    live.stop();
                }
            }
        }
        if let Some((gid, gname, sid, sname)) = removed {
            self.save_configuration();
            CaptureResultDto::ok("removed", context, gid, gname, sid, sname)
        } else {
            CaptureResultDto::ok(
                "notFound",
                context,
                group_id.to_string(),
                String::new(),
                source_id.to_string(),
                process_name.to_string(),
            )
        }
    }

    fn toggle_process_source(
        &self,
        group_id: &str,
        group_name: &str,
        process_name: &str,
        process_id: u32,
        context: String,
    ) -> CaptureResultDto {
        let existing = self.inner.read().ok().and_then(|inner| {
            let group = inner
                .groups
                .iter()
                .find(|g| {
                    (!group_id.is_empty() && g.id.eq_ignore_ascii_case(group_id))
                        || (!group_name.is_empty() && g.name().eq_ignore_ascii_case(group_name))
                })
                .or_else(|| inner.groups.first())?;
            let match_src = group.sources().into_iter().find(|s| {
                s.source_type == AudioSourceType::ProcessLoopback
                    && ((process_id > 0 && s.process_id == process_id)
                        || (!process_name.is_empty()
                            && s.name().eq_ignore_ascii_case(process_name)))
            })?;
            Some((group.id.clone(), match_src.id.clone()))
        });

        if let Some((gid, sid)) = existing {
            self.remove_source(&gid, &sid, process_name, context)
        } else {
            self.add_process_source(group_id, group_name, process_name, process_id, context)
        }
    }
}

fn flatten_sources(groups: &[Arc<AudioMixerGroup>]) -> Vec<Arc<AudioSourceModel>> {
    let mut flat = Vec::new();
    for g in groups {
        flat.extend(g.sources());
    }
    flat
}

fn find_source_in_groups(
    groups: &[Arc<AudioMixerGroup>],
    source_id: &str,
    source_name: &str,
) -> Option<Arc<AudioSourceModel>> {
    for g in groups {
        for s in g.sources() {
            if (!source_id.is_empty() && s.id.eq_ignore_ascii_case(source_id))
                || (!source_name.is_empty() && s.name().eq_ignore_ascii_case(source_name))
            {
                return Some(s);
            }
        }
    }
    None
}

/// Detects the best outbound local LAN IPv4 address matching `MainViewModel.DetectLocalIp`.
pub fn detect_local_ip(target_hint: Option<&str>, binding_mode: Option<&str>) -> String {
    if let Some(mode) = binding_mode {
        if !mode.trim().is_empty() && !mode.eq_ignore_ascii_case(BINDING_MODE_DEFAULT) {
            if let Some(resolved) = resolve_bind_ip(mode, target_hint) {
                return resolved;
            }
        }
    }

    if let Some(hint) = target_hint {
        if let Ok(ip) = hint.trim().parse::<Ipv4Addr>() {
            if !ip.is_loopback() && !ip.is_unspecified() {
                if let Some(local) = probe_route_local_ip(ip, 6980) {
                    return local;
                }
            }
        }
    }

    if let Some(best) = get_best_physical_lan_ip() {
        return best;
    }

    if let Some(local) = probe_route_local_ip(Ipv4Addr::new(8, 8, 8, 8), 65530) {
        return local;
    }

    "127.0.0.1".to_string()
}

fn probe_route_local_ip(target: Ipv4Addr, port: u16) -> Option<String> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect((target, port)).ok()?;
    let ip = sock.local_addr().ok()?.ip();
    match ip {
        std::net::IpAddr::V4(v4) if !v4.is_loopback() && !v4.is_link_local() => {
            Some(v4.to_string())
        }
        _ => None,
    }
}
