use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::ffi::OsString;
#[cfg(windows)]
use std::os::windows::ffi::OsStringExt;

const IGNORED_CAPTURE_PROCESSES: &[&str] = &[
    "wewillvban",
    "wewill-vban",
    "wewillvbanplugin",
    "streamdock",
    "streamdeck",
    "explorer",
    "searchhost",
    "startmenuexperiencehost",
    "shellexperiencehost",
    "lockapp",
    "dwm",
    "csrss",
    "idle",
];

fn is_ignored_process(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    IGNORED_CAPTURE_PROCESSES.contains(&lower.as_str())
}

#[cfg(windows)]
fn process_name_for_pid(pid: u32) -> Option<String> {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };

    if pid == 0 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok || len == 0 {
            return None;
        }
        let full = OsString::from_wide(&buf[..len as usize]);
        let stem = Path::new(&full).file_stem()?.to_string_lossy().into_owned();
        if stem.is_empty() {
            None
        } else {
            Some(stem)
        }
    }
}

#[cfg(windows)]
pub fn get_foreground_capture_target() -> (u32, String) {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumChildWindows, GetForegroundWindow, GetWindowThreadProcessId,
    };

    struct EnumCtx {
        parent_pid: u32,
        child_pid: u32,
    }

    unsafe extern "system" fn enum_child_cb(child_hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut EnumCtx);
        let mut cpid = 0u32;
        GetWindowThreadProcessId(child_hwnd, Some(&mut cpid));
        if cpid != 0 && cpid != ctx.parent_pid {
            ctx.child_pid = cpid;
            return BOOL(0);
        }
        BOOL(1)
    }

    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return (0, String::new());
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return (0, String::new());
        }
        let Some(name) = process_name_for_pid(pid) else {
            return (0, String::new());
        };

        if name.eq_ignore_ascii_case("ApplicationFrameHost") {
            let mut ctx = EnumCtx {
                parent_pid: pid,
                child_pid: 0,
            };
            let _ = EnumChildWindows(
                hwnd,
                Some(enum_child_cb),
                LPARAM((&mut ctx as *mut EnumCtx) as isize),
            );
            if ctx.child_pid != 0 {
                if let Some(child_name) = process_name_for_pid(ctx.child_pid) {
                    if !is_ignored_process(&child_name) {
                        return (ctx.child_pid, child_name);
                    }
                    return (0, String::new());
                }
            }
        }

        if is_ignored_process(&name) {
            return (0, String::new());
        }
        (pid, name)
    }
}

#[cfg(not(windows))]
pub fn get_foreground_capture_target() -> (u32, String) {
    (0, String::new())
}

#[cfg(windows)]
pub fn is_main_app_running() -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };

    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return false;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = false;
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let end = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe = String::from_utf16_lossy(&entry.szExeFile[..end]);
                if exe.eq_ignore_ascii_case("WeWillVBAN.exe")
                    || exe.eq_ignore_ascii_case("wewill-vban.exe")
                {
                    found = true;
                    break;
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        found
    }
}

#[cfg(not(windows))]
pub fn is_main_app_running() -> bool {
    false
}

#[cfg(windows)]
fn read_hkcu_string(subkey: &str, value_name: &str) -> Option<String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_SZ,
    };

    let sub_w: Vec<u16> = subkey.encode_utf16().chain(Some(0)).collect();
    let val_w: Vec<u16> = value_name.encode_utf16().chain(Some(0)).collect();

    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let mut data_type = REG_SZ;
        let mut byte_len = 0u32;
        let ok_size = RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut data_type),
            None,
            Some(&mut byte_len),
        )
        .is_ok();
        if !ok_size || byte_len == 0 {
            let _ = RegCloseKey(hkey);
            return None;
        }
        let mut buf = vec![0u8; byte_len as usize];
        let ok_read = RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut data_type),
            Some(buf.as_mut_ptr()),
            Some(&mut byte_len),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if !ok_read {
            return None;
        }
        let u16_slice: Vec<u16> = buf[..byte_len as usize]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|&ch| ch != 0)
            .collect();
        let s = String::from_utf16_lossy(&u16_slice).trim().to_string();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }
}

pub fn find_app_executable_path() -> Option<PathBuf> {
    // 1. %APPDATA%\WeWillVBAN\app_path.txt
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let path_file = PathBuf::from(appdata).join("WeWillVBAN").join("app_path.txt");
        if let Ok(raw) = std::fs::read_to_string(path_file) {
            let p = PathBuf::from(raw.trim());
            if p.is_file() {
                return Some(p);
            }
        }
    }

    #[cfg(windows)]
    {
        // 2. HKCU\...\Run\WeWillVBAN
        if let Some(val) = read_hkcu_string(
            r"Software\Microsoft\Windows\CurrentVersion\Run",
            "WeWillVBAN",
        ) {
            let clean = val
                .replace('"', "")
                .replace("--tray", "")
                .replace("-tray", "");
            let p = PathBuf::from(clean.trim());
            if p.is_file() {
                return Some(p);
            }
        }

        // 3. HKCU\Software\WeWillVBAN\InstallPath
        if let Some(dir) = read_hkcu_string(r"Software\WeWillVBAN", "InstallPath") {
            for exe in ["WeWillVBAN.exe", "wewill-vban.exe"] {
                let p = PathBuf::from(dir.trim()).join(exe);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }

    // 4. Relative alongside plugin directory
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(dir) = exe_path.parent() {
            for base in [dir.to_path_buf(), dir.join("..")] {
                for exe in ["WeWillVBAN.exe", "wewill-vban.exe"] {
                    let cand = base.join(exe);
                    if cand.is_file() {
                        return cand.canonicalize().ok().or(Some(cand));
                    }
                }
            }
        }
    }

    None
}

pub fn spawn_main_app_tray(exe_path: &Path) -> std::io::Result<()> {
    let mut cmd = Command::new(exe_path);
    cmd.arg("--tray");
    if let Some(parent) = exe_path.parent() {
        cmd.current_dir(parent);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn().map(|_| ())
}
