use std::collections::HashMap;
use std::sync::atomic::{AtomicI32, Ordering};

use crate::config::KeybindItemConfig;

pub const MOD_ALT: u32 = 0x0001;
pub const MOD_CONTROL: u32 = 0x0002;
pub const MOD_SHIFT: u32 = 0x0004;
pub const MOD_WIN: u32 = 0x0008;
pub const MOD_NOREPEAT: u32 = 0x4000;

/// Bitflag wrapper matching `WeWillVBAN.SystemIntegration.KeyModifiers`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KeyModifiers(pub u32);

impl KeyModifiers {
    pub const NONE: Self = Self(0);
    pub const CTRL_SHIFT: Self = Self(MOD_CONTROL | MOD_SHIFT);

    pub fn format_display(self, key: &str) -> String {
        if key.trim().is_empty() || key.eq_ignore_ascii_case("None") {
            return "None".to_string();
        }
        let mut parts = Vec::new();
        if (self.0 & MOD_CONTROL) != 0 {
            parts.push("Ctrl");
        }
        if (self.0 & MOD_ALT) != 0 {
            parts.push("Alt");
        }
        if (self.0 & MOD_SHIFT) != 0 {
            parts.push("Shift");
        }
        if (self.0 & MOD_WIN) != 0 {
            parts.push("Win");
        }
        let cleaned = if key.len() == 2 && key.starts_with('D') && key.as_bytes()[1].is_ascii_digit()
        {
            &key[1..]
        } else {
            key
        };
        parts.push(cleaned);
        parts.join(" + ")
    }
}

#[derive(Debug, Clone)]
pub struct RegisteredHotkey {
    pub id: i32,
    pub action_id: String,
    pub vk: u32,
    pub modifiers: u32,
}

/// Builds the default global hotkey list matching `MainWindow.LoadAndApplyConfiguredHotkeys`.
pub fn default_keybinds(group_ids: &[String], source_ids: &[String]) -> Vec<KeybindItemConfig> {
    let cs = KeyModifiers::CTRL_SHIFT.0;
    let mut list = vec![
        KeybindItemConfig {
            action_id: "master_mute".to_string(),
            action_name: "Master Mute".to_string(),
            key: "M".to_string(),
            modifiers: cs,
        },
        KeybindItemConfig {
            action_id: "focused_mute".to_string(),
            action_name: "Focused Source Mute".to_string(),
            key: "Space".to_string(),
            modifiers: cs,
        },
        KeybindItemConfig {
            action_id: "focus_next".to_string(),
            action_name: "Cycle Next Source".to_string(),
            key: "Down".to_string(),
            modifiers: cs,
        },
        KeybindItemConfig {
            action_id: "focus_prev".to_string(),
            action_name: "Cycle Previous Source".to_string(),
            key: "Up".to_string(),
            modifiers: cs,
        },
    ];

    for (idx, gid) in group_ids.iter().enumerate() {
        let (key, mods) = if idx < 9 {
            (format!("D{}", idx + 1), cs)
        } else {
            ("None".to_string(), 0)
        };
        list.push(KeybindItemConfig {
            action_id: format!("group_{gid}"),
            action_name: format!("Mute Group {}", idx + 1),
            key,
            modifiers: mods,
        });
    }

    for sid in source_ids {
        list.push(KeybindItemConfig {
            action_id: format!("source_{sid}"),
            action_name: "Mute Source".to_string(),
            key: "None".to_string(),
            modifiers: 0,
        });
    }

    list
}

/// Maps key name strings (matching WPF `Key` names) to Win32 virtual key codes.
pub fn key_name_to_vk(name: &str) -> Option<u32> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("None") {
        return None;
    }
    let upper = trimmed.to_ascii_uppercase();
    if upper.len() == 1 {
        let b = upper.as_bytes()[0];
        if b.is_ascii_alphabetic() || b.is_ascii_digit() {
            return Some(b as u32);
        }
    }
    if upper.len() == 2 && upper.starts_with('D') && upper.as_bytes()[1].is_ascii_digit() {
        return Some(upper.as_bytes()[1] as u32);
    }
    match upper.as_str() {
        "SPACE" => Some(0x20),
        "UP" => Some(0x26),
        "DOWN" => Some(0x28),
        "LEFT" => Some(0x25),
        "RIGHT" => Some(0x27),
        "ENTER" | "RETURN" => Some(0x0D),
        "ESCAPE" | "ESC" => Some(0x1B),
        "TAB" => Some(0x09),
        "INSERT" => Some(0x2D),
        "DELETE" => Some(0x2E),
        "HOME" => Some(0x24),
        "END" => Some(0x23),
        "PAGEUP" => Some(0x21),
        "PAGEDOWN" => Some(0x22),
        "MINUS" | "OEMMINUS" => Some(0xBD),
        "EQUALS" | "PLUS" | "OEMPLUS" => Some(0xBB),
        "COMMA" | "OEMCOMMA" => Some(0xBC),
        "PERIOD" | "OEMPERIOD" => Some(0xBE),
        "SLASH" | "OEM2" => Some(0xBF),
        "BACKSLASH" | "OEM5" => Some(0xDC),
        "SEMICOLON" | "OEM1" => Some(0xBA),
        "QUOTE" | "OEM7" => Some(0xDE),
        "OPENBRACKET" | "OEM4" => Some(0xDB),
        "CLOSEBRACKET" | "OEM6" => Some(0xDD),
        "BACKTICK" | "OEM3" => Some(0xC0),
        "F1" => Some(0x70),
        "F2" => Some(0x71),
        "F3" => Some(0x72),
        "F4" => Some(0x73),
        "F5" => Some(0x74),
        "F6" => Some(0x75),
        "F7" => Some(0x76),
        "F8" => Some(0x77),
        "F9" => Some(0x78),
        "F10" => Some(0x79),
        "F11" => Some(0x7A),
        "F12" => Some(0x7B),
        _ => None,
    }
}

static NEXT_HOTKEY_ID: AtomicI32 = AtomicI32::new(9000);

/// Manages Win32 global hotkeys bound to a window handle (or thread message queue when `hwnd == 0`).
pub struct HotKeyManager {
    registered: HashMap<i32, RegisteredHotkey>,
}

impl Default for HotKeyManager {
    fn default() -> Self {
        Self::new()
    }
}

impl HotKeyManager {
    pub fn new() -> Self {
        Self {
            registered: HashMap::new(),
        }
    }

    pub fn register(&mut self, action_id: &str, key_name: &str, modifiers: u32) -> Option<i32> {
        let vk = key_name_to_vk(key_name)?;
        let id = NEXT_HOTKEY_ID.fetch_add(1, Ordering::Relaxed);
        let mods = modifiers | MOD_NOREPEAT;

        #[cfg(windows)]
        {
            use windows::Win32::UI::Input::KeyboardAndMouse::{
                RegisterHotKey, HOT_KEY_MODIFIERS,
            };
            let ok = unsafe { RegisterHotKey(None, id, HOT_KEY_MODIFIERS(mods), vk).is_ok() };
            if !ok {
                return None;
            }
        }

        self.registered.insert(
            id,
            RegisteredHotkey {
                id,
                action_id: action_id.to_string(),
                vk,
                modifiers: mods,
            },
        );
        Some(id)
    }

    pub fn action_for_id(&self, id: i32) -> Option<&str> {
        self.registered.get(&id).map(|h| h.action_id.as_str())
    }

    pub fn unregister_all(&mut self) {
        #[cfg(windows)]
        {
            use windows::Win32::UI::Input::KeyboardAndMouse::UnregisterHotKey;
            for &id in self.registered.keys() {
                unsafe {
                    let _ = UnregisterHotKey(None, id);
                }
            }
        }
        self.registered.clear();
    }
}

impl Drop for HotKeyManager {
    fn drop(&mut self) {
        self.unregister_all();
    }
}

#[derive(Debug, Clone, Default)]
pub struct HotkeyReloadReport {
    pub registered: usize,
    pub failed: Vec<String>,
}

fn apply_keybinds(manager: &mut HotKeyManager, keybinds: &[KeybindItemConfig]) -> HotkeyReloadReport {
    manager.unregister_all();
    let mut report = HotkeyReloadReport::default();
    for kb in keybinds {
        if kb.key.trim().is_empty() || kb.key.eq_ignore_ascii_case("None") {
            continue;
        }
        let label = format!(
            "{} ({})",
            kb.action_name,
            KeyModifiers(kb.modifiers).format_display(&kb.key)
        );
        if manager.register(&kb.action_id, &kb.key, kb.modifiers).is_some() {
            report.registered += 1;
        } else {
            #[cfg(windows)]
            let err_code = unsafe { windows::Win32::Foundation::GetLastError().0 };
            #[cfg(not(windows))]
            let err_code = 0u32;
            crate::platform::log_message(&format!(
                "HotkeyService: failed to register {label} (Win32 error {err_code})"
            ));
            report.failed.push(label);
        }
    }
    report
}

struct ReloadRequest {
    keybinds: Vec<KeybindItemConfig>,
    reply: std::sync::mpsc::Sender<HotkeyReloadReport>,
}

/// Dedicated Win32 message-loop thread that calls `RegisterHotKey` / `GetMessageW`
/// and dispatches `WM_HOTKEY` events to the provided action callback.
pub struct HotkeyService {
    #[cfg(windows)]
    thread_id: u32,
    pending_reload: std::sync::Arc<std::sync::Mutex<Option<ReloadRequest>>>,
    join_handle: Option<std::thread::JoinHandle<()>>,
}

impl HotkeyService {
    pub fn start(
        initial_keybinds: Vec<KeybindItemConfig>,
        callback: std::sync::Arc<dyn Fn(&str) + Send + Sync + 'static>,
    ) -> Self {
        let pending_reload: std::sync::Arc<std::sync::Mutex<Option<ReloadRequest>>> =
            std::sync::Arc::new(std::sync::Mutex::new(None));
        let reload_slot = std::sync::Arc::clone(&pending_reload);

        #[cfg(windows)]
        {
            let (tid_tx, tid_rx) = std::sync::mpsc::channel::<u32>();
            let join_handle = std::thread::Builder::new()
                .name("WeWillVBAN-Hotkeys".to_string())
                .spawn(move || {
                    use windows::Win32::System::Threading::GetCurrentThreadId;
                    use windows::Win32::UI::WindowsAndMessaging::{
                        GetMessageW, PeekMessageW, MSG, PM_NOREMOVE, WM_APP, WM_HOTKEY,
                    };
                    const WM_RELOAD_HOTKEYS: u32 = WM_APP + 1;

                    // Force creation of the Win32 thread message queue before exposing `tid`
                    // so immediate `PostThreadMessageW` calls from `reload()` never get dropped.
                    let mut init_msg = MSG::default();
                    unsafe {
                        let _ = PeekMessageW(&mut init_msg, None, 0, 0, PM_NOREMOVE);
                    }
                    let tid = unsafe { GetCurrentThreadId() };
                    let _ = tid_tx.send(tid);

                    let mut manager = HotKeyManager::new();
                    let initial_report = apply_keybinds(&mut manager, &initial_keybinds);
                    if initial_report.registered > 0 || !initial_report.failed.is_empty() {
                        crate::platform::log_message(&format!(
                            "HotkeyService: registered {} hotkey(s), {} failed.",
                            initial_report.registered,
                            initial_report.failed.len()
                        ));
                    }

                    let mut msg = MSG::default();
                    loop {
                        let ret = unsafe { GetMessageW(&mut msg, None, 0, 0) };
                        if ret.0 <= 0 {
                            break;
                        }
                        if msg.message == WM_HOTKEY {
                            let id = msg.wParam.0 as i32;
                            if let Some(action) = manager.action_for_id(id) {
                                callback(action);
                            }
                        } else if msg.message == WM_RELOAD_HOTKEYS {
                            let next = reload_slot.lock().ok().and_then(|mut g| g.take());
                            if let Some(req) = next {
                                let report = apply_keybinds(&mut manager, &req.keybinds);
                                crate::platform::log_message(&format!(
                                    "HotkeyService: reloaded {} hotkey(s), {} failed.",
                                    report.registered,
                                    report.failed.len()
                                ));
                                let _ = req.reply.send(report);
                            }
                        }
                    }

                    manager.unregister_all();
                })
                .ok();

            let thread_id = tid_rx.recv().unwrap_or(0);
            Self {
                thread_id,
                pending_reload,
                join_handle,
            }
        }

        #[cfg(not(windows))]
        {
            let _ = (initial_keybinds, callback, reload_slot);
            Self {
                pending_reload,
                join_handle: None,
            }
        }
    }

    pub fn reload(&self, keybinds: Vec<KeybindItemConfig>) -> HotkeyReloadReport {
        let (reply_tx, reply_rx) = std::sync::mpsc::channel();
        if let Ok(mut guard) = self.pending_reload.lock() {
            *guard = Some(ReloadRequest {
                keybinds,
                reply: reply_tx,
            });
        }
        #[cfg(windows)]
        if self.thread_id != 0 {
            use windows::Win32::Foundation::{LPARAM, WPARAM};
            use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_APP};
            let ok = unsafe {
                PostThreadMessageW(self.thread_id, WM_APP + 1, WPARAM(0), LPARAM(0)).is_ok()
            };
            if ok {
                return reply_rx
                    .recv_timeout(std::time::Duration::from_millis(500))
                    .unwrap_or_default();
            }
        }
        let _ = reply_rx;
        HotkeyReloadReport::default()
    }
}

impl Drop for HotkeyService {
    fn drop(&mut self) {
        #[cfg(windows)]
        if self.thread_id != 0 {
            use windows::Win32::Foundation::{LPARAM, WPARAM};
            use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT};
            unsafe {
                let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}
