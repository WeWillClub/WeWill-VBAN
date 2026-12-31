#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use wewill_vban::app::AppState;
use wewill_vban::ipc::{NamedPipeIpcServer, PIPE_FULL_PATH};
use wewill_vban::platform::{check_for_updates, log_message, HotkeyService};
use wewill_vban::ui::tray::SystemTray;
use wewill_vban::ui::WeWillVbanApp;

fn main() -> Result<()> {
    // Capture any panic + backtrace into startup.log (critical under windows_subsystem = "windows").
    std::panic::set_hook(Box::new(|info| {
        let bt = std::backtrace::Backtrace::force_capture();
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "<unknown>".to_string());
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "<non-string panic payload>".to_string()
        };
        log_message(&format!(
            "PANIC at {location}: {payload}\nBacktrace:\n{bt}"
        ));
    }));

    let args: Vec<String> = std::env::args().skip(1).collect();
    log_message(&format!(
        "App starting... PID={}, Args: {}",
        std::process::id(),
        args.join(" ")
    ));

    let is_safe_start = args.iter().any(|a| {
        a.eq_ignore_ascii_case("--safe-start")
            || a.eq_ignore_ascii_case("-safe-start")
            || a.eq_ignore_ascii_case("--restart")
            || a.eq_ignore_ascii_case("--force")
    });
    let start_in_tray = args.iter().any(|a| {
        a.eq_ignore_ascii_case("--minimized")
            || a.eq_ignore_ascii_case("--tray")
            || a.eq_ignore_ascii_case("-tray")
    });

    // Single-instance coordination.
    log_message("Step 1/7: Single-instance coordination...");
    let _mutex_guard = if is_safe_start {
        log_message("Safe start requested: terminating existing instances...");
        kill_other_wewill_processes();
        let guard = acquire_single_instance_mutex();
        log_message(&format!(
            "Mutex after safe-start: acquired={}",
            guard.is_some()
        ));
        guard
    } else {
        match acquire_single_instance_mutex() {
            Some(guard) => {
                log_message("Single-instance mutex acquired.");
                Some(guard)
            }
            None => {
                log_message("Existing instance detected. Sending showwindow signal...");
                if try_signal_existing_instance() {
                    log_message("Existing instance signaled successfully. Exiting.");
                    return Ok(());
                }
                log_message("Existing instance unresponsive; terminating stale instance...");
                kill_other_wewill_processes();
                let guard = acquire_single_instance_mutex();
                log_message(&format!(
                    "Mutex after stale-instance cleanup: acquired={}",
                    guard.is_some()
                ));
                guard
            }
        }
    };

    log_message("Step 2/7: Saving executable path...");
    save_app_executable_path();

    log_message("Step 3/7: Initializing AppState (loading config, groups, WASAPI sources)...");
    // Initialize AppState on a background MTA thread so COM calls (COINIT_MULTITHREADED)
    // never contaminate the main GUI thread, which winit initializes as STA (OleInitialize).
    let state = std::thread::Builder::new()
        .name("WeWillVBAN-Init".to_string())
        .spawn(AppState::new)
        .map_err(|e| anyhow::anyhow!("Failed to spawn init thread: {e}"))?
        .join()
        .map_err(|_| anyhow::anyhow!("AppState init thread panicked"))?;
    let state = Arc::new(state);
    state.window_visible.store(!start_in_tray, std::sync::atomic::Ordering::Release);
    log_message(&format!(
        "AppState initialized: {} group(s), local_ip={}, curve={}",
        state.groups().len(),
        state.local_ip(),
        state.volume_curve()
    ));

    log_message("Step 4/7: Starting NamedPipeIpcServer runtime...");
    let ipc_host: Arc<dyn wewill_vban::ipc::IpcHost> = Arc::clone(&state) as _;
    let ipc_server = Arc::new(NamedPipeIpcServer::with_enabled_flag(
        ipc_host,
        Arc::clone(&state.ipc_enabled),
    ));

    // Run Tokio IPC runtime on a dedicated background thread.
    let ipc_handle = Arc::clone(&ipc_server);
    let ipc_spawn = std::thread::Builder::new()
        .name("WeWillVBAN-IPC-Runtime".to_string())
        .spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
            else {
                log_message("ERROR: Failed to build Tokio IPC runtime.");
                return;
            };
            rt.block_on(async move {
                log_message("IPC runtime started.");
                ipc_handle.start();
                loop {
                    tokio::time::sleep(Duration::from_secs(3600)).await;
                }
            });
        });
    log_message(&format!("IPC thread spawn ok={}", ipc_spawn.is_ok()));

    // Lightweight background meter/bandwidth tick thread:
    // - Runs meter decay at ~30 FPS strictly when window is visible OR Stream Deck IPC is connected.
    // - Sleeps 250 ms when idle in tray (near-zero CPU while streaming without UI open).
    // - Updates bandwidth monitor at 1 Hz only while window is visible.
    {
        let tick_state = Arc::clone(&state);
        let tick_ipc = Arc::clone(&ipc_server);
        std::thread::Builder::new()
            .name("WeWillVBAN-MeterTick".to_string())
            .spawn(move || {
                let mut last_bw = std::time::Instant::now();
                while !tick_state.exit_requested.load(std::sync::atomic::Ordering::Acquire) {
                    let visible = tick_state.window_visible.load(std::sync::atomic::Ordering::Acquire);
                    let ipc_active = tick_ipc.is_enabled() && tick_ipc.has_clients();
                    if visible || ipc_active {
                        tick_state.tick_meters();
                        if visible && last_bw.elapsed() >= Duration::from_secs(1) {
                            last_bw = std::time::Instant::now();
                            tick_state.tick_bandwidth();
                        }
                        std::thread::sleep(Duration::from_millis(33));
                    } else {
                        std::thread::sleep(Duration::from_millis(250));
                    }
                }
            })
            .ok();
    }

    // One-shot startup update check (3 s delay, zero background polling).
    if state.check_updates_on_startup() {
        let upd_state = Arc::clone(&state);
        std::thread::Builder::new()
            .name("WeWillVBAN-UpdateCheck".to_string())
            .spawn(move || {
                std::thread::sleep(Duration::from_secs(3));
                let res = check_for_updates();
                upd_state.set_latest_update(res);
            })
            .ok();
    }

    log_message("Step 5/7: Initializing SystemTray...");
    let tray = match SystemTray::new(Arc::clone(&state)) {
        Ok(t) => {
            log_message("SystemTray created successfully.");
            Some(t)
        }
        Err(e) => {
            log_message(&format!("SystemTray init failed (continuing without tray): {e}"));
            None
        }
    };

    log_message("Step 6/7: Starting HotkeyService...");
    let hk_state = Arc::clone(&state);
    let hotkeys = Arc::new(HotkeyService::start(
        state.effective_keybinds(),
        Arc::new(move |action_id| {
            hk_state.dispatch_hotkey_action(action_id);
        }),
    ));
    log_message("HotkeyService started.");

    // Bridge IPC showwindow / tray wakeups to eframe's idle hidden ROOT viewport.
    let tray_wake_handle = tray.as_ref().map(|_| Arc::clone(&state));
    let _ = tray_wake_handle;

    log_message(&format!(
        "Step 7/7: Running eframe with hidden ROOT + destructible child viewport (start_open={})...",
        !start_in_tray
    ));

    let root_viewport = eframe::egui::ViewportBuilder::default()
        .with_title(wewill_vban::ui::tray::HOST_WINDOW_TITLE)
        .with_position([-32000.0, -32000.0])
        .with_inner_size([1.0, 1.0])
        .with_decorations(false)
        .with_taskbar(false)
        .with_visible(false);

    let native_options = eframe::NativeOptions {
        viewport: root_viewport,
        vsync: true,
        hardware_acceleration: eframe::HardwareAcceleration::Preferred,
        ..Default::default()
    };

    let app_state = Arc::clone(&state);
    let app_hk = Arc::clone(&hotkeys);
    let result = eframe::run_native(
        "WeWillVBAN_Host",
        native_options,
        Box::new(move |cc| {
            // Register Segoe UI + Vazirmatn (Regular + Bold) before frame 0 so FontFamily::Name("bold")
            // is immediately active on the very first pass.
            wewill_vban::ui::theme::install_fonts(&cc.egui_ctx);

            // Let a tiny watcher thread wake ROOT immediately when IPC/secondary launcher sets show_window_requested.
            let watcher_state = Arc::clone(&app_state);
            let watcher_ctx = cc.egui_ctx.clone();
            std::thread::Builder::new()
                .name("WeWillVBAN-ShowWatcher".to_string())
                .spawn(move || {
                    loop {
                        if watcher_state.exit_requested.load(std::sync::atomic::Ordering::Acquire) {
                            watcher_ctx.request_repaint_of(eframe::egui::ViewportId::ROOT);
                            break;
                        }
                        if watcher_state.show_window_requested.load(std::sync::atomic::Ordering::Acquire) {
                            wewill_vban::ui::tray::wake_host_window_win32();
                            watcher_ctx.request_repaint_of(eframe::egui::ViewportId::ROOT);
                        }
                        std::thread::sleep(Duration::from_millis(120));
                    }
                })
                .ok();

            Ok(Box::new(WeWillVbanApp::new(
                app_state,
                tray,
                Some(app_hk),
                !start_in_tray,
            )))
        }),
    );

    if let Err(ref e) = result {
        log_message(&format!("ERROR: eframe::run_native returned error: {e}"));
    }

    state.exit_requested.store(true, std::sync::atomic::Ordering::Release);
    ipc_server.shutdown();
    state.shutdown();
    log_message("App exiting.");

    result.map_err(|e| anyhow::anyhow!("GUI error: {e}"))
}

fn save_app_executable_path() {
    if let Ok(exe) = std::env::current_exe() {
        let dir = wewill_vban::config::config_folder();
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("app_path.txt"), exe.to_string_lossy().as_bytes());
    }
}

#[cfg(windows)]
struct MutexGuard(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Drop for MutexGuard {
    fn drop(&mut self) {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::ReleaseMutex;
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

#[cfg(windows)]
fn acquire_single_instance_mutex() -> Option<MutexGuard> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;

    let name: Vec<u16> = "Local\\WeWillVBAN_SingleInstance_Mutex"
        .encode_utf16()
        .chain(Some(0))
        .collect();
    unsafe {
        let handle = CreateMutexW(None, true, PCWSTR(name.as_ptr())).ok()?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = windows::Win32::Foundation::CloseHandle(handle);
            return None;
        }
        Some(MutexGuard(handle))
    }
}

#[cfg(not(windows))]
struct MutexGuard;

#[cfg(not(windows))]
fn acquire_single_instance_mutex() -> Option<MutexGuard> {
    Some(MutexGuard)
}

#[cfg(windows)]
fn try_signal_existing_instance() -> bool {
    use std::io::Write;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        PostMessageW, RegisterWindowMessageW, HWND_BROADCAST,
    };

    let msg_name: Vec<u16> = "WeWillVBAN_RestoreWindowMessage"
        .encode_utf16()
        .chain(Some(0))
        .collect();
    unsafe {
        let msg_id = RegisterWindowMessageW(PCWSTR(msg_name.as_ptr()));
        if msg_id != 0 {
            let _ = PostMessageW(HWND_BROADCAST, msg_id, WPARAM(0), LPARAM(0));
        }
    }

    if let Ok(mut pipe) = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(PIPE_FULL_PATH)
    {
        let _ = pipe.write_all(b"{\"action\":\"showwindow\"}\n");
        let _ = pipe.flush();
        return true;
    }
    false
}

#[cfg(not(windows))]
fn try_signal_existing_instance() -> bool {
    let _ = PIPE_FULL_PATH;
    false
}

/// Forcefully terminates any other running `wewill-vban` / `WeWillVBAN` processes.
#[cfg(windows)]
fn kill_other_wewill_processes() {
    use windows::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, TerminateProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
        PROCESS_TERMINATE,
    };

    let my_pid = std::process::id();
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            log_message("kill_other_wewill_processes: CreateToolhelp32Snapshot failed.");
            return;
        };
        if snapshot == INVALID_HANDLE_VALUE {
            log_message("kill_other_wewill_processes: snapshot handle invalid.");
            return;
        }

        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        let mut scanned = 0u32;
        let mut killed = 0u32;
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                scanned += 1;
                let pid = entry.th32ProcessID;
                if pid != my_pid {
                    let end = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let exe_name = String::from_utf16_lossy(&entry.szExeFile[..end])
                        .to_ascii_lowercase();
                    if exe_name == "wewill-vban.exe" || exe_name == "wewillvban.exe" {
                        log_message(&format!("Force killing stale process PID={pid} ({exe_name})..."));
                        if let Ok(handle) =
                            OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid)
                        {
                            let _ = TerminateProcess(handle, 1);
                            let _ = WaitForSingleObject(handle, 800);
                            let _ = CloseHandle(handle);
                            killed += 1;
                        }
                    }
                }
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }

        let _ = CloseHandle(snapshot);
        log_message(&format!(
            "kill_other_wewill_processes complete: scanned={scanned}, killed={killed}"
        ));
    }
}

#[cfg(not(windows))]
fn kill_other_wewill_processes() {}
