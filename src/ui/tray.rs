use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use eframe::egui;
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::app::AppState;
use crate::platform::log_message;
use crate::ui::theme::LOGO_ICON_PNG;

pub const HOST_WINDOW_TITLE: &str = "WeWillVBAN_Host";
pub const WINDOW_TITLE: &str = "WeWill VBAN - Pro Audio Router & VBAN Streamer";

static HOST_HWND: AtomicIsize = AtomicIsize::new(0);

/// Manages the Windows system tray icon on blocking background threads (0% CPU).
pub struct SystemTray {
    tray: Mutex<Option<TrayIcon>>,
    root_ctx: Arc<Mutex<Option<egui::Context>>>,
}

impl SystemTray {
    pub fn new(state: Arc<AppState>) -> Result<Self, String> {
        let menu = Menu::new();
        let open_item = MenuItem::new("Open WeWill VBAN", true, None);
        let restart_item = MenuItem::new("Restart App (Safe)", true, None);
        let exit_item = MenuItem::new("Exit Completely", true, None);

        let open_id = open_item.id().clone();
        let restart_id = restart_item.id().clone();
        let exit_id = exit_item.id().clone();

        menu.append(&open_item).map_err(|e| e.to_string())?;
        menu.append(&restart_item).map_err(|e| e.to_string())?;
        menu.append(&exit_item).map_err(|e| e.to_string())?;

        let icon = build_tray_icon()?;

        let tray_icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("WeWill VBAN Audio Streamer")
            .with_icon(icon)
            .build()
            .map_err(|e| e.to_string())?;

        let root_ctx: Arc<Mutex<Option<egui::Context>>> = Arc::new(Mutex::new(None));

        {
            let state = Arc::clone(&state);
            let ctx_slot = Arc::clone(&root_ctx);
            thread::Builder::new()
                .name("TrayMenuListener".to_string())
                .spawn(move || {
                    while let Ok(event) = MenuEvent::receiver().recv() {
                        if event.id == open_id {
                            trigger_open_window(&state, &ctx_slot);
                        } else if event.id == restart_id {
                            trigger_safe_restart(&state, &ctx_slot);
                            break;
                        } else if event.id == exit_id {
                            trigger_exit(&state, &ctx_slot);
                            break;
                        }
                    }
                })
                .ok();
        }

        {
            let state = Arc::clone(&state);
            let ctx_slot = Arc::clone(&root_ctx);
            thread::Builder::new()
                .name("TrayClickListener".to_string())
                .spawn(move || {
                    while let Ok(event) = TrayIconEvent::receiver().recv() {
                        let should_open = matches!(
                            event,
                            TrayIconEvent::DoubleClick {
                                button: MouseButton::Left,
                                ..
                            } | TrayIconEvent::Click {
                                button: MouseButton::Left,
                                button_state: MouseButtonState::Up,
                                ..
                            }
                        );
                        if should_open {
                            trigger_open_window(&state, &ctx_slot);
                        }
                    }
                })
                .ok();
        }

        Ok(Self {
            tray: Mutex::new(Some(tray_icon)),
            root_ctx,
        })
    }

    pub fn set_root_context(&self, ctx: egui::Context) {
        if let Ok(mut guard) = self.root_ctx.lock() {
            if guard.is_none() {
                *guard = Some(ctx);
            }
        }
    }

    pub fn wake_root(&self) {
        if let Ok(guard) = self.root_ctx.lock() {
            if let Some(ctx) = guard.as_ref() {
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
        }
    }

    pub fn destroy(&self) {
        if let Ok(mut guard) = self.tray.lock() {
            if let Some(icon) = guard.take() {
                let _ = icon.set_visible(false);
                drop(icon);
            }
        }
    }
}

impl Drop for SystemTray {
    fn drop(&mut self) {
        self.destroy();
    }
}

fn trigger_open_window(state: &AppState, ctx_slot: &Arc<Mutex<Option<egui::Context>>>) {
    log_message("Tray: open window requested.");
    state.show_window_requested.store(true, Ordering::Release);
    if state.gui_open.load(Ordering::Acquire) {
        restore_window_win32();
    }
    // Always post a real Win32 paint wake directly to HOST_HWND: eframe 0.29's
    // UserEvent::RequestRepaint can silently drop wakeups due to cumulative_pass_nr checks.
    wake_host_window_win32();
    if let Ok(guard) = ctx_slot.lock() {
        if let Some(ctx) = guard.as_ref() {
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
    }
}

#[cfg(windows)]
fn resolve_host_hwnd() -> Option<windows::Win32::Foundation::HWND> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;

    let cached = HOST_HWND.load(Ordering::Acquire);
    if cached != 0 {
        return Some(HWND(cached as *mut core::ffi::c_void));
    }
    let title: Vec<u16> = HOST_WINDOW_TITLE.encode_utf16().chain(Some(0)).collect();
    unsafe {
        if let Ok(hwnd) = FindWindowW(None, PCWSTR(title.as_ptr())) {
            if !hwnd.0.is_null() {
                HOST_HWND.store(hwnd.0 as isize, Ordering::Release);
                return Some(hwnd);
            }
        }
    }
    None
}

#[cfg(windows)]
pub fn wake_host_window_win32() {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::Graphics::Gdi::{RedrawWindow, RDW_INTERNALPAINT, RDW_INVALIDATE};
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_PAINT};

    if let Some(hwnd) = resolve_host_hwnd() {
        unsafe {
            let _ = RedrawWindow(hwnd, None, None, RDW_INVALIDATE | RDW_INTERNALPAINT);
            let _ = PostMessageW(hwnd, WM_PAINT, WPARAM(0), LPARAM(0));
        }
    }
}

#[cfg(not(windows))]
pub fn wake_host_window_win32() {}

fn post_close_to_host_window() {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};

        if let Some(hwnd) = resolve_host_hwnd() {
            unsafe {
                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

fn spawn_exit_watchdog() {
    // Normally ROOT processes WM_CLOSE / ViewportEvent::Close in <20 ms, runs on_exit(),
    // removes the tray icon cleanly, and returns from main(). If a WASAPI driver hangs inside
    // stop()/join(), exit immediately WITHOUT locking AppState.inner.
    thread::Builder::new()
        .name("TrayExitWatchdog".to_string())
        .spawn(move || {
            thread::sleep(std::time::Duration::from_millis(1200));
            log_message("Tray: exit watchdog forcing process exit.");
            std::process::exit(0);
        })
        .ok();
}

fn trigger_safe_restart(state: &Arc<AppState>, ctx_slot: &Arc<Mutex<Option<egui::Context>>>) {
    log_message("Tray: safe restart requested.");
    state.exit_requested.store(true, Ordering::Release);
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).arg("--safe-start").spawn();
    }
    if let Ok(guard) = ctx_slot.lock() {
        if let Some(ctx) = guard.as_ref() {
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
    }
    post_close_to_host_window();
    spawn_exit_watchdog();
}

fn trigger_exit(state: &Arc<AppState>, ctx_slot: &Arc<Mutex<Option<egui::Context>>>) {
    log_message("Tray: exit completely requested.");
    state.exit_requested.store(true, Ordering::Release);
    if let Ok(guard) = ctx_slot.lock() {
        if let Some(ctx) = guard.as_ref() {
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
    }
    post_close_to_host_window();
    spawn_exit_watchdog();
}

#[cfg(windows)]
pub fn restore_window_win32() {
    use windows::core::PCWSTR;
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
    };

    let title: Vec<u16> = WINDOW_TITLE.encode_utf16().chain(Some(0)).collect();
    unsafe {
        if let Ok(hwnd) = FindWindowW(None, PCWSTR(title.as_ptr())) {
            if !hwnd.0.is_null() {
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = ShowWindow(hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(hwnd);
            }
        }
    }
}

#[cfg(windows)]
pub fn hide_host_window_win32() {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::COLORREF;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos,
        SetWindowTextW, GWL_EXSTYLE, LWA_ALPHA, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOSIZE, SWP_NOZORDER, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    };

    if let Some(hwnd) = resolve_host_hwnd() {
        unsafe {
            // Keep the 1x1 offscreen host window technically "shown" (alpha=0, click-through,
            // no WS_EX_APPWINDOW, empty title) so Windows still delivers WM_PAINT when waking
            // ROOT, while Task Manager classifies the process under Background processes (not Apps)
            // and excludes it from Alt-Tab and the taskbar.
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let new_ex = (ex & !(WS_EX_APPWINDOW.0 as isize))
                | (WS_EX_TOOLWINDOW.0 as isize)
                | (WS_EX_NOACTIVATE.0 as isize)
                | (WS_EX_LAYERED.0 as isize)
                | (WS_EX_TRANSPARENT.0 as isize);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex);
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA);
            let empty = [0u16];
            let _ = SetWindowTextW(hwnd, PCWSTR(empty.as_ptr()));
            let _ = SetWindowPos(
                hwnd,
                None,
                -32000,
                -32000,
                1,
                1,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
}

#[cfg(not(windows))]
pub fn hide_host_window_win32() {}

#[cfg(not(windows))]
pub fn restore_window_win32() {}

fn build_tray_icon() -> Result<Icon, String> {
    if let Ok(img) = image::load_from_memory_with_format(LOGO_ICON_PNG, image::ImageFormat::Png) {
        let resized = img.resize_exact(32, 32, image::imageops::FilterType::Lanczos3);
        let rgba = resized.to_rgba8();
        let (w, h) = rgba.dimensions();
        return Icon::from_rgba(rgba.into_raw(), w, h).map_err(|e| e.to_string());
    }

    const SIZE: usize = 16;
    let mut rgba = vec![0u8; SIZE * SIZE * 4];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let dx = x as f32 - 7.5;
            let dy = y as f32 - 7.5;
            let dist = (dx * dx + dy * dy).sqrt();
            let off = (y * SIZE + x) * 4;
            if dist <= 7.0 {
                rgba[off] = 100;
                rgba[off + 1] = 200;
                rgba[off + 2] = 0;
                rgba[off + 3] = 255;
            }
        }
    }
    Icon::from_rgba(rgba, SIZE as u32, SIZE as u32).map_err(|e| e.to_string())
}
