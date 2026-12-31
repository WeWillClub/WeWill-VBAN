/// Metadata describing a running process discovered by [`get_audio_processes`].
///
/// Mirrors `WeWillVBAN.Audio.ProcessAudioInfo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessAudioInfo {
    pub process_id: u32,
    pub process_name: String,
    pub main_window_title: String,
    pub executable_path: String,
    pub is_emitting_audio: bool,
}

impl ProcessAudioInfo {
    pub fn display_title(&self) -> String {
        if !self.main_window_title.trim().is_empty() {
            format!(
                "{} - \"{}\" (PID: {})",
                self.process_name, self.main_window_title, self.process_id
            )
        } else {
            format!("{} (PID: {})", self.process_name, self.process_id)
        }
    }
}

/// Deduplicates and sorts discovered processes: `is_emitting_audio DESC`, then `process_name ASC`.
pub fn sort_audio_processes(list: &mut [ProcessAudioInfo]) {
    list.sort_by(|a, b| {
        b.is_emitting_audio
            .cmp(&a.is_emitting_audio)
            .then_with(|| a.process_name.to_ascii_lowercase().cmp(&b.process_name.to_ascii_lowercase()))
            .then_with(|| a.process_id.cmp(&b.process_id))
    });
}

/// Enumerates active WASAPI render audio sessions (`is_emitting_audio = true`) followed by
/// interactive processes with titled main windows (`pid > 4`), deduplicated by PID and sorted.
#[cfg(windows)]
pub fn get_audio_processes() -> Vec<ProcessAudioInfo> {
    use std::collections::{HashMap, HashSet};

    use windows::core::Interface;
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::Media::Audio::{
        eMultimedia, eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
        MMDeviceEnumerator,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    };

    use crate::audio::native::ensure_com_initialized;

    ensure_com_initialized();

    let mut seen_pids: HashSet<u32> = HashSet::new();
    let mut results: Vec<ProcessAudioInfo> = Vec::new();

    // Collect visible main window titles per PID once for enrichment and Step 2.
    struct EnumCtx<'a> {
        self_pid: u32,
        titles: &'a mut HashMap<u32, String>,
    }

    let mut window_titles: HashMap<u32, String> = HashMap::new();
    let mut enum_ctx = EnumCtx {
        self_pid: std::process::id(),
        titles: &mut window_titles,
    };
    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if unsafe { IsWindowVisible(hwnd) }.as_bool() {
            let mut pid: u32 = 0;
            unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
            let ctx = unsafe { &mut *(lparam.0 as *mut EnumCtx<'_>) };
            // Skip system PIDs and our own process: GetWindowTextW sends a synchronous
            // WM_GETTEXT message to windows owned by the calling process, which causes a
            // cross-thread deadlock if the GUI thread is waiting on or busy during enum.
            if pid > 4 && pid != ctx.self_pid {
                let mut buf = [0u16; 512];
                let copied = unsafe { GetWindowTextW(hwnd, &mut buf) };
                if copied > 0 {
                    let len = (copied as usize).min(buf.len());
                    let title = String::from_utf16_lossy(&buf[..len]);
                    if !title.trim().is_empty() {
                        ctx.titles.entry(pid).or_insert(title);
                    }
                }
            }
        }
        BOOL(1)
    }

    unsafe {
        let _ = EnumWindows(
            Some(enum_cb),
            LPARAM((&mut enum_ctx as *mut EnumCtx<'_>) as isize),
        );
    }

    // 1. Active WASAPI render audio sessions.
    unsafe {
        if let Ok(enumerator) =
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        {
            if let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) {
                if let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) {
                    if let Ok(sessions) = manager.GetSessionEnumerator() {
                        if let Ok(count) = sessions.GetCount() {
                            for i in 0..count {
                                if let Ok(ctrl) = sessions.GetSession(i) {
                                    if let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() {
                                        if let Ok(pid) = ctrl2.GetProcessId() {
                                            if pid > 0 && seen_pids.insert(pid) {
                                                let title = window_titles
                                                    .get(&pid)
                                                    .cloned()
                                                    .unwrap_or_default();
                                                if let Some(info) =
                                                    try_get_process_info(pid, title, true)
                                                {
                                                    results.push(info);
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. Remaining interactive processes with titled main windows (pid > 4).
    for (pid, title) in window_titles {
        if pid <= 4 || !seen_pids.insert(pid) {
            continue;
        }
        if let Some(info) = try_get_process_info(pid, title, false) {
            results.push(info);
        }
    }

    sort_audio_processes(&mut results);
    results
}

#[cfg(not(windows))]
pub fn get_audio_processes() -> Vec<ProcessAudioInfo> {
    Vec::new()
}

#[cfg(windows)]
fn try_get_process_info(
    pid: u32,
    main_window_title: String,
    is_emitting_audio: bool,
) -> Option<ProcessAudioInfo> {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };

    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 1024];
        let mut size: u32 = buf.len() as u32;
        let exe_path = if QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
        .is_ok()
        {
            String::from_utf16_lossy(&buf[..size as usize])
        } else {
            String::new()
        };
        let _ = CloseHandle(handle);

        let process_name = if !exe_path.is_empty() {
            std::path::Path::new(&exe_path)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| format!("PID_{pid}"))
        } else {
            format!("PID_{pid}")
        };

        Some(ProcessAudioInfo {
            process_id: pid,
            process_name,
            main_window_title,
            executable_path: exe_path,
            is_emitting_audio,
        })
    }
}
