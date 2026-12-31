const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APP_VALUE_NAME: &str = "WeWillVBAN";

/// Checks whether WeWill VBAN is registered to launch on Windows logon.
#[cfg(windows)]
pub fn is_startup_enabled() -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    };

    let subkey: Vec<u16> = RUN_SUBKEY.encode_utf16().chain(Some(0)).collect();
    let val_name: Vec<u16> = APP_VALUE_NAME.encode_utf16().chain(Some(0)).collect();
    let mut hkey = HKEY::default();

    unsafe {
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return false;
        }
        let mut size: u32 = 0;
        let res = RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            None,
            None,
            Some(&mut size),
        );
        let _ = RegCloseKey(hkey);
        res.is_ok() && size > 2
    }
}

#[cfg(not(windows))]
pub fn is_startup_enabled() -> bool {
    false
}

/// Enables or disables starting WeWill VBAN silently with `--tray` on Windows logon.
#[cfg(windows)]
pub fn set_startup(enable: bool) -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
        KEY_SET_VALUE, REG_SZ,
    };

    let subkey: Vec<u16> = RUN_SUBKEY.encode_utf16().chain(Some(0)).collect();
    let val_name: Vec<u16> = APP_VALUE_NAME.encode_utf16().chain(Some(0)).collect();
    let mut hkey = HKEY::default();

    unsafe {
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
        .is_err()
        {
            return false;
        }

        let ok = if enable {
            if let Ok(exe_path) = std::env::current_exe() {
                let cmd = format!("\"{}\" --tray", exe_path.display());
                let wide: Vec<u16> = cmd.encode_utf16().chain(Some(0)).collect();
                let bytes = std::slice::from_raw_parts(
                    wide.as_ptr() as *const u8,
                    wide.len() * std::mem::size_of::<u16>(),
                );
                RegSetValueExW(hkey, PCWSTR(val_name.as_ptr()), 0, REG_SZ, Some(bytes)).is_ok()
            } else {
                false
            }
        } else {
            // Deleting a missing value is treated as success.
            let _ = RegDeleteValueW(hkey, PCWSTR(val_name.as_ptr()));
            true
        };

        let _ = RegCloseKey(hkey);
        ok
    }
}

#[cfg(not(windows))]
pub fn set_startup(_enable: bool) -> bool {
    false
}
