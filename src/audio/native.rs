#[cfg(windows)]
use std::sync::{Arc, Condvar, Mutex};
#[cfg(windows)]
use std::time::Duration;

#[cfg(windows)]
use windows::core::{implement, w, Interface, Result as WinResult, GUID};
#[cfg(windows)]
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
#[cfg(windows)]
use windows::Win32::Media::Audio::{
    eCapture, eMultimedia, eRender, ActivateAudioInterfaceAsync,
    IActivateAudioInterfaceAsyncOperation, IActivateAudioInterfaceCompletionHandler,
    IActivateAudioInterfaceCompletionHandler_Impl, IAudioClient, IMMDeviceEnumerator,
    MMDeviceEnumerator, AUDIOCLIENT_ACTIVATION_PARAMS, AUDIOCLIENT_ACTIVATION_PARAMS_0,
    AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS,
    DEVICE_STATE_ACTIVE, PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
    PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE, VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
    WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
};
#[cfg(windows)]
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ,
};
#[cfg(windows)]
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
#[cfg(windows)]
use windows::Win32::System::Variant::{VT_BLOB, VT_LPWSTR};
#[cfg(windows)]
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, PROPERTYKEY};

/// `PKEY_Device_FriendlyName` (`{A45C254E-DF1C-4EFD-8020-67D146A850E0}`, 14).
#[cfg(windows)]
const PKEY_DEVICE_FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xA45C_254E_DF1C_4EFD_8020_67D146A850E0),
    pid: 14,
};

/// Metadata describing an active Windows audio endpoint (speaker/output or microphone/input).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

/// `MEDIASUBTYPE_IEEE_FLOAT` (`00000003-0000-0010-8000-00AA00389B71`).
#[cfg(windows)]
const MEDIASUBTYPE_IEEE_FLOAT: GUID = GUID::from_u128(0x0000_0003_0000_0010_8000_00AA_0038_9B71);

use crate::audio::converter::{InputEncoding, InputFormat, TARGET_CHANNELS, TARGET_SAMPLE_RATE};

/// Default activation timeout for WASAPI Process Loopback (5 seconds).
pub const PROCESS_LOOPBACK_ACTIVATION_TIMEOUT_MS: u64 = 5_000;

/// Raw `WAVE_FORMAT_PCM` and `WAVE_FORMAT_IEEE_FLOAT` / `WAVE_FORMAT_EXTENSIBLE` tags.
pub const WAVE_FORMAT_PCM: u16 = 0x0001;
pub const WAVE_FORMAT_IEEE_FLOAT: u16 = 0x0003;
pub const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

/// Initializes COM on the calling thread in MTA mode (idempotent, ignores `RPC_E_CHANGED_MODE`).
#[cfg(windows)]
pub fn ensure_com_initialized() {
    // SAFETY: Standard per-thread COM initialization.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

#[cfg(not(windows))]
pub fn ensure_com_initialized() {}

/// RAII wrapper around a Win32 event `HANDLE`.
#[cfg(windows)]
pub struct WinEvent(pub HANDLE);

#[cfg(windows)]
impl WinEvent {
    pub fn new() -> WinResult<Self> {
        // SAFETY: Auto-reset, initially non-signaled, unnamed event.
        let handle = unsafe { CreateEventW(None, false, false, None)? };
        Ok(Self(handle))
    }

    pub fn wait(&self, timeout_ms: u32) -> bool {
        // SAFETY: Handle is owned and valid for the lifetime of `self`.
        unsafe { WaitForSingleObject(self.0, timeout_ms) == WAIT_OBJECT_0 }
    }
}

#[cfg(windows)]
impl Drop for WinEvent {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Event handle is uniquely owned by this wrapper.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

#[cfg(windows)]
struct SendAudioClient(IAudioClient);

// SAFETY: `IAudioClient` is activated in MTA (`COINIT_MULTITHREADED`) and handed off
// once from the activation callback thread to the caller thread.
#[cfg(windows)]
unsafe impl Send for SendAudioClient {}

#[cfg(windows)]
struct ActivationResult {
    completed: bool,
    result_code: i32,
    audio_client: Option<SendAudioClient>,
}

#[cfg(windows)]
#[implement(IActivateAudioInterfaceCompletionHandler)]
struct AudioActivationHandler {
    state: Arc<(Mutex<ActivationResult>, Condvar)>,
}

#[cfg(windows)]
impl IActivateAudioInterfaceCompletionHandler_Impl for AudioActivationHandler_Impl {
    fn ActivateCompleted(
        &self,
        activate_operation: Option<&IActivateAudioInterfaceAsyncOperation>,
    ) -> WinResult<()> {
        let (lock, cvar) = &*self.state;
        let mut hr_val: i32 = -1;
        let mut client_opt: Option<SendAudioClient> = None;

        if let Some(op) = activate_operation {
            let mut activate_hr = windows::core::HRESULT(0);
            let mut unk: Option<windows::core::IUnknown> = None;
            // SAFETY: Valid COM async operation provided by Windows callback.
            unsafe {
                if op.GetActivateResult(&mut activate_hr, &mut unk).is_ok() {
                    hr_val = activate_hr.0;
                    if activate_hr.is_ok() {
                        if let Some(u) = unk {
                            if let Ok(client) = u.cast::<IAudioClient>() {
                                client_opt = Some(SendAudioClient(client));
                            }
                        }
                    }
                }
            }
        }

        if let Ok(mut guard) = lock.lock() {
            guard.completed = true;
            guard.result_code = hr_val;
            guard.audio_client = client_opt;
            cvar.notify_all();
        }
        Ok(())
    }
}

/// Activates a Windows 10 Build 20348+ / Windows 11 WASAPI Process Loopback `IAudioClient`
/// for `process_id` using `ActivateAudioInterfaceAsync` and a `VT_BLOB` `PROPVARIANT`.
#[cfg(windows)]
pub fn activate_process_loopback(
    process_id: u32,
    include_process_tree: bool,
    timeout_ms: u64,
) -> Result<IAudioClient, String> {
    ensure_com_initialized();

    let mut activation_params = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: process_id,
                ProcessLoopbackMode: if include_process_tree {
                    PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE
                } else {
                    PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE
                },
            },
        },
    };

    // Build a raw x64/x86 PROPVARIANT with VT_BLOB (65) pointing at `activation_params`.
    // Layout: vt (u16 at 0), cbSize (u32 at 8), pBlobData (*mut u8 at 16 on x64 / 12 on x86).
    let mut prop_var_aligned = [0u64; 3]; // 24 bytes, 8-byte aligned
    let prop_var_raw: &mut [u8; 24] = unsafe {
        &mut *(&mut prop_var_aligned as *mut [u64; 3] as *mut [u8; 24])
    };
    let vt_bytes = VT_BLOB.0.to_le_bytes();
    prop_var_raw[0] = vt_bytes[0];
    prop_var_raw[1] = vt_bytes[1];

    let param_size = std::mem::size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32;
    let size_bytes = param_size.to_le_bytes();
    prop_var_raw[8..12].copy_from_slice(&size_bytes);

    let data_ptr = (&mut activation_params as *mut AUDIOCLIENT_ACTIVATION_PARAMS) as usize;
    let ptr_offset = if std::mem::size_of::<usize>() == 8 {
        16
    } else {
        12
    };
    let ptr_bytes = data_ptr.to_le_bytes();
    prop_var_raw[ptr_offset..ptr_offset + ptr_bytes.len()].copy_from_slice(&ptr_bytes);

    let state = Arc::new((
        Mutex::new(ActivationResult {
            completed: false,
            result_code: -1,
            audio_client: None,
        }),
        Condvar::new(),
    ));

    let handler: IActivateAudioInterfaceCompletionHandler = AudioActivationHandler {
        state: Arc::clone(&state),
    }
    .into();

    let prop_var_ptr = prop_var_raw.as_ptr() as *const _;
    // SAFETY: `activation_params` and `prop_var_raw` remain alive until completion or timeout;
    // Wait: we block until completion below before returning.
    let _async_op = unsafe {
        ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(prop_var_ptr),
            &handler,
        )
        .map_err(|e| format!("ActivateAudioInterfaceAsync failed: {e}"))?
    };

    let (lock, cvar) = &*state;
    let timeout = Duration::from_millis(timeout_ms);
    let guard = lock
        .lock()
        .map_err(|_| "activation mutex poisoned".to_string())?;
    let (guard, wait_res) = cvar
        .wait_timeout_while(guard, timeout, |r| !r.completed)
        .map_err(|_| "activation wait failed".to_string())?;

    if wait_res.timed_out() && !guard.completed {
        return Err(format!(
            "WASAPI Process Loopback activation timed out for PID {process_id}"
        ));
    }
    if guard.result_code < 0 {
        return Err(format!(
            "WASAPI Process Loopback activation failed for PID {process_id}: HRESULT 0x{:08X}",
            guard.result_code
        ));
    }
    guard
        .audio_client
        .as_ref()
        .map(|c| c.0.clone())
        .ok_or_else(|| "WASAPI Process Loopback returned null IAudioClient".to_string())
}

/// Copies a COM-allocated `WAVEFORMATEX` (including trailing `cbSize` bytes) into an owned `Vec<u8>`
/// and frees the original COM allocation.
///
/// # Safety
/// `ptr` must be null or a valid pointer returned by `IAudioClient::GetMixFormat` via `CoTaskMemAlloc`.
#[cfg(windows)]
pub unsafe fn copy_and_free_wave_format(ptr: *mut WAVEFORMATEX) -> Option<Vec<u8>> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: Caller guarantees `ptr` was allocated by `CoTaskMemAlloc` for `WAVEFORMATEX`.
    let header_size = std::mem::size_of::<WAVEFORMATEX>();
    let cb_size = (*ptr).cbSize as usize;
    let total = header_size + cb_size;
    let slice = std::slice::from_raw_parts(ptr as *const u8, total);
    let owned = slice.to_vec();
    CoTaskMemFree(Some(ptr as *const _));
    Some(owned)
}

/// Queries the mix format bytes of the default render endpoint.
#[cfg(windows)]
pub fn default_render_mix_format() -> Option<Vec<u8>> {
    ensure_com_initialized();
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .ok()?;
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None).ok()?;
        let p_fmt = client.GetMixFormat().ok()?;
        copy_and_free_wave_format(p_fmt)
    }
}

/// Queries the default or specified capture endpoint `IAudioClient` and its mix format.
#[cfg(windows)]
pub fn open_capture_endpoint(device_id: Option<&str>) -> Result<(IAudioClient, String), String> {
    ensure_com_initialized();
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .map_err(|e| format!("MMDeviceEnumerator failed: {e}"))?;

        let device = match device_id.filter(|id| !id.trim().is_empty() && *id != "default") {
            Some(id) => {
                let wide: Vec<u16> = id.encode_utf16().chain(std::iter::once(0)).collect();
                enumerator
                    .GetDevice(windows::core::PCWSTR(wide.as_ptr()))
                    .or_else(|_| enumerator.GetDefaultAudioEndpoint(eCapture, eMultimedia))
                    .map_err(|e| format!("GetDevice failed: {e}"))?
            }
            None => enumerator
                .GetDefaultAudioEndpoint(eCapture, eMultimedia)
                .map_err(|e| format!("GetDefaultAudioEndpoint(eCapture) failed: {e}"))?,
        };

        let id_pwstr = device
            .GetId()
            .map_err(|e| format!("IMMDevice::GetId failed: {e}"))?;
        let resolved_id = id_pwstr.to_string().unwrap_or_else(|_| "default".to_string());
        CoTaskMemFree(Some(id_pwstr.0 as *const _));

        let client: IAudioClient = device
            .Activate(CLSCTX_ALL, None)
            .map_err(|e| format!("IMMDevice::Activate(IAudioClient) failed: {e}"))?;
        Ok((client, resolved_id))
    }
}

/// Queries the default or specified render endpoint `IAudioClient` for speaker/system loopback capture.
#[cfg(windows)]
pub fn open_render_endpoint(device_id: Option<&str>) -> Result<(IAudioClient, String), String> {
    ensure_com_initialized();
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .map_err(|e| format!("MMDeviceEnumerator failed: {e}"))?;

        let device = match device_id.filter(|id| !id.trim().is_empty() && *id != "default") {
            Some(id) => {
                let wide: Vec<u16> = id.encode_utf16().chain(std::iter::once(0)).collect();
                enumerator
                    .GetDevice(windows::core::PCWSTR(wide.as_ptr()))
                    .or_else(|_| enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia))
                    .map_err(|e| format!("GetDevice failed: {e}"))?
            }
            None => enumerator
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .map_err(|e| format!("GetDefaultAudioEndpoint(eRender) failed: {e}"))?,
        };

        let id_pwstr = device
            .GetId()
            .map_err(|e| format!("IMMDevice::GetId failed: {e}"))?;
        let resolved_id = id_pwstr.to_string().unwrap_or_else(|_| "default".to_string());
        CoTaskMemFree(Some(id_pwstr.0 as *const _));

        let client: IAudioClient = device
            .Activate(CLSCTX_ALL, None)
            .map_err(|e| format!("IMMDevice::Activate(IAudioClient) failed: {e}"))?;
        Ok((client, resolved_id))
    }
}

/// Queries the default render endpoint `IAudioClient` for system loopback capture.
#[cfg(windows)]
pub fn open_default_render_endpoint() -> Result<IAudioClient, String> {
    open_render_endpoint(None).map(|(client, _)| client)
}

/// Lists active Windows audio endpoints (`is_capture = true` for microphones/inputs,
/// `false` for speakers/outputs), sorted with the default endpoint first.
#[cfg(windows)]
pub fn list_audio_endpoints(is_capture: bool) -> Vec<AudioDeviceInfo> {
    ensure_com_initialized();
    let data_flow = if is_capture { eCapture } else { eRender };
    let mut devices = Vec::new();

    unsafe {
        let Ok(enumerator) =
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return devices;
        };

        let default_id = enumerator
            .GetDefaultAudioEndpoint(data_flow, eMultimedia)
            .ok()
            .and_then(|dev| {
                let id_pwstr = dev.GetId().ok()?;
                let id = id_pwstr.to_string().ok();
                CoTaskMemFree(Some(id_pwstr.0 as *const _));
                id
            })
            .unwrap_or_default();

        let Ok(collection) = enumerator.EnumAudioEndpoints(data_flow, DEVICE_STATE_ACTIVE) else {
            return devices;
        };
        let Ok(count) = collection.GetCount() else {
            return devices;
        };

        for i in 0..count {
            let Ok(device) = collection.Item(i) else {
                continue;
            };
            let Ok(id_pwstr) = device.GetId() else {
                continue;
            };
            let id = id_pwstr.to_string().unwrap_or_default();
            CoTaskMemFree(Some(id_pwstr.0 as *const _));
            if id.is_empty() {
                continue;
            }

            let mut name = String::new();
            if let Ok(store) = device.OpenPropertyStore(STGM_READ) {
                let store: IPropertyStore = store;
                if let Ok(val) = store.GetValue(&PKEY_DEVICE_FRIENDLY_NAME) {
                    let raw_bytes =
                        std::slice::from_raw_parts((&val as *const _) as *const u8, 16);
                    let vt = u16::from_le_bytes([raw_bytes[0], raw_bytes[1]]);
                    if vt == VT_LPWSTR.0 {
                        let ptr = std::ptr::read_unaligned(
                            raw_bytes.as_ptr().add(8) as *const *mut u16,
                        );
                        if !ptr.is_null() {
                            if let Ok(s) = windows::core::PWSTR(ptr).to_string() {
                                name = s.trim().to_string();
                            }
                        }
                    }
                }
            }
            if name.is_empty() {
                name = if is_capture {
                    format!("Input Device {}", i + 1)
                } else {
                    format!("Output Device {}", i + 1)
                };
            }

            let is_default = !default_id.is_empty() && id.eq_ignore_ascii_case(&default_id);
            devices.push(AudioDeviceInfo {
                id,
                name,
                is_default,
            });
        }
    }

    devices.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
    devices
}

/// Placeholder helper used on non-Windows targets.
#[cfg(not(windows))]
pub fn list_audio_endpoints(_is_capture: bool) -> Vec<AudioDeviceInfo> {
    Vec::new()
}

/// Builds a fallback 48 kHz, 2-channel, 32-bit IEEE float `WAVEFORMATEX` byte buffer.
pub fn fallback_48k_stereo_f32_bytes() -> Vec<u8> {
    let mut buf = vec![0u8; 18]; // sizeof(WAVEFORMATEX)
    buf[0..2].copy_from_slice(&WAVE_FORMAT_IEEE_FLOAT.to_le_bytes()); // wFormatTag
    buf[2..4].copy_from_slice(&(TARGET_CHANNELS as u16).to_le_bytes()); // nChannels
    buf[4..8].copy_from_slice(&TARGET_SAMPLE_RATE.to_le_bytes()); // nSamplesPerSec
    let byte_rate = TARGET_SAMPLE_RATE * (TARGET_CHANNELS as u32) * 4;
    buf[8..12].copy_from_slice(&byte_rate.to_le_bytes()); // nAvgBytesPerSec
    let block_align = (TARGET_CHANNELS as u16) * 4;
    buf[12..14].copy_from_slice(&block_align.to_le_bytes()); // nBlockAlign
    buf[14..16].copy_from_slice(&32_u16.to_le_bytes()); // wBitsPerSample
    buf[16..18].copy_from_slice(&0_u16.to_le_bytes()); // cbSize
    buf
}

/// Converts raw `WAVEFORMATEX` / `WAVEFORMATEXTENSIBLE` bytes into [`InputFormat`].
#[cfg(windows)]
pub fn parse_wave_format(raw: &[u8]) -> InputFormat {
    if raw.len() < std::mem::size_of::<WAVEFORMATEX>() {
        return InputFormat {
            sample_rate: TARGET_SAMPLE_RATE,
            channels: TARGET_CHANNELS,
            encoding: InputEncoding::Float32,
            block_align: TARGET_CHANNELS * 4,
        };
    }

    // SAFETY: `raw` is at least `sizeof(WAVEFORMATEX)` bytes long; read unaligned to avoid UB.
    let wf: WAVEFORMATEX = unsafe { std::ptr::read_unaligned(raw.as_ptr() as *const WAVEFORMATEX) };
    let mut is_float = wf.wFormatTag == WAVE_FORMAT_IEEE_FLOAT;

    if wf.wFormatTag == WAVE_FORMAT_EXTENSIBLE && raw.len() >= std::mem::size_of::<WAVEFORMATEXTENSIBLE>()
    {
        let ext: WAVEFORMATEXTENSIBLE =
            unsafe { std::ptr::read_unaligned(raw.as_ptr() as *const WAVEFORMATEXTENSIBLE) };
        let subformat = ext.SubFormat;
        if subformat == MEDIASUBTYPE_IEEE_FLOAT {
            is_float = true;
        }
    }

    let encoding = if is_float {
        InputEncoding::Float32
    } else {
        match wf.wBitsPerSample {
            16 => InputEncoding::Int16,
            24 => InputEncoding::Int24,
            32 => InputEncoding::Int32,
            _ => InputEncoding::Float32,
        }
    };

    InputFormat {
        sample_rate: wf.nSamplesPerSec,
        channels: wf.nChannels as usize,
        encoding,
        block_align: wf.nBlockAlign as usize,
    }
}

/// Placeholder helper used on non-Windows targets.
#[cfg(not(windows))]
pub fn parse_wave_format(_raw: &[u8]) -> InputFormat {
    InputFormat {
        sample_rate: TARGET_SAMPLE_RATE,
        channels: TARGET_CHANNELS,
        encoding: InputEncoding::Float32,
        block_align: TARGET_CHANNELS * 4,
    }
}

/// Suppress unused import warning for `w` if not referenced elsewhere.
#[cfg(windows)]
#[allow(dead_code)]
fn _keep_w_macro() {
    let _ = w!("VAD\\Process_Loopback");
}
