use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::thread::{self, JoinHandle};

use crate::audio::converter::{convert_to_48k_stereo_f32, TARGET_CHANNELS, TARGET_SAMPLE_RATE};
use crate::audio::process_loopback::CaptureSharedState;
use crate::audio::source::{AudioSource, AudioSourceType, SamplesCallback};
use crate::config::new_id;

/// Captures full system or specific render device playback audio via WASAPI loopback.
///
/// Mirrors `WeWillVBAN.Audio.SystemAudioCapture`.
pub struct SystemAudioCapture {
    id: String,
    name: String,
    device_id: String,
    shared: CaptureSharedState,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Default for SystemAudioCapture {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemAudioCapture {
    pub fn new() -> Self {
        Self::with_device(None, None)
    }

    pub fn with_device(device_id: Option<String>, friendly_name: Option<String>) -> Self {
        let resolved_id = device_id
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "default".to_string());
        let resolved_name = friendly_name
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "System Audio (Default Output)".to_string());

        Self {
            id: new_id(),
            name: resolved_name,
            device_id: resolved_id,
            shared: CaptureSharedState::new(1.0, false),
            thread: Mutex::new(None),
        }
    }
}

impl AudioSource for SystemAudioCapture {
    fn id(&self) -> &str {
        &self.id
    }

    fn name(&self) -> String {
        self.name.clone()
    }

    fn source_type(&self) -> AudioSourceType {
        AudioSourceType::SystemAudio
    }

    fn process_id(&self) -> u32 {
        0
    }

    fn device_id(&self) -> String {
        self.device_id.clone()
    }

    fn volume(&self) -> f32 {
        f32::from_bits(self.shared.volume_bits.load(Ordering::Relaxed))
    }

    fn set_volume(&self, volume: f32) {
        self.shared
            .volume_bits
            .store(volume.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    fn is_muted(&self) -> bool {
        self.shared.is_muted.load(Ordering::Relaxed)
    }

    fn set_muted(&self, muted: bool) {
        self.shared.is_muted.store(muted, Ordering::Relaxed);
    }

    fn peak_level(&self) -> f32 {
        f32::from_bits(self.shared.peak_bits.load(Ordering::Relaxed))
    }

    fn rms_level(&self) -> f32 {
        f32::from_bits(self.shared.rms_bits.load(Ordering::Relaxed))
    }

    fn is_active(&self) -> bool {
        self.thread.lock().map(|g| g.is_some()).unwrap_or(false)
    }

    fn set_samples_callback(&self, cb: SamplesCallback) {
        if let Ok(mut guard) = self.shared.callback.write() {
            *guard = Some(cb);
        }
    }

    fn start(&self) {
        let Ok(mut slot) = self.thread.lock() else {
            return;
        };
        if slot.is_some() {
            return;
        }
        self.shared.stop_flag.store(false, Ordering::Release);
        let shared = self.shared.clone();
        let dev_id = if self.device_id == "default" {
            None
        } else {
            Some(self.device_id.clone())
        };

        let handle = thread::Builder::new()
            .name("SystemAudioLoopback".to_string())
            .spawn(move || {
                #[cfg(windows)]
                system_loopback_windows(dev_id, shared);
                #[cfg(not(windows))]
                {
                    let _ = (dev_id, shared);
                }
            })
            .ok();
        *slot = handle;
    }

    fn stop(&self) {
        self.shared.stop_flag.store(true, Ordering::Release);
        if let Ok(mut slot) = self.thread.lock() {
            if let Some(handle) = slot.take() {
                let _ = handle.join();
            }
        }
        self.shared.clear_levels();
    }
}

impl Drop for SystemAudioCapture {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(windows)]
fn system_loopback_windows(device_id: Option<String>, shared: CaptureSharedState) {
    use windows::Win32::Media::Audio::{
        IAudioCaptureClient, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK, WAVEFORMATEX,
    };

    use crate::audio::native::{
        copy_and_free_wave_format, fallback_48k_stereo_f32_bytes, open_render_endpoint,
        parse_wave_format, WinEvent,
    };

    let Ok((audio_client, _resolved_id)) = open_render_endpoint(device_id.as_deref()) else {
        shared.clear_levels();
        return;
    };

    let fmt_bytes = unsafe {
        audio_client
            .GetMixFormat()
            .ok()
            .and_then(|p| copy_and_free_wave_format(p))
    }
    .unwrap_or_else(fallback_48k_stereo_f32_bytes);

    let input_format = parse_wave_format(&fmt_bytes);
    let block_align = input_format.effective_block_align();

    let init_res = unsafe {
        audio_client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
            500_000, // 50 ms
            0,
            fmt_bytes.as_ptr() as *const WAVEFORMATEX,
            None,
        )
    };
    if init_res.is_err() {
        shared.clear_levels();
        return;
    }

    let Ok(event) = WinEvent::new() else {
        shared.clear_levels();
        return;
    };
    if unsafe { audio_client.SetEventHandle(event.0) }.is_err() {
        shared.clear_levels();
        return;
    }

    let Ok(capture_client): windows::core::Result<IAudioCaptureClient> =
        (unsafe { audio_client.GetService() })
    else {
        shared.clear_levels();
        return;
    };

    if unsafe { audio_client.Start() }.is_err() {
        shared.clear_levels();
        return;
    }

    let mut record_buf: Vec<u8> = vec![0u8; 4096];
    let mut converted_buf: Vec<f32> = vec![0.0_f32; (TARGET_SAMPLE_RATE as usize) * TARGET_CHANNELS / 10];

    while !shared.stop_flag.load(Ordering::Acquire) {
        if !event.wait(50) {
            continue;
        }
        if shared.stop_flag.load(Ordering::Acquire) {
            break;
        }

        loop {
            let Ok(packet_size) = (unsafe { capture_client.GetNextPacketSize() }) else {
                break;
            };
            if packet_size == 0 {
                break;
            }

            let mut p_data: *mut u8 = std::ptr::null_mut();
            let mut frames_read: u32 = 0;
            let mut flags: u32 = 0;

            if unsafe {
                capture_client.GetBuffer(&mut p_data, &mut frames_read, &mut flags, None, None)
            }
            .is_err()
            {
                break;
            }

            let byte_count = (frames_read as usize).saturating_mul(block_align);
            if byte_count > 0 {
                if record_buf.len() < byte_count {
                    record_buf.resize(byte_count, 0);
                }
                if (flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0 || p_data.is_null() {
                    record_buf[..byte_count].fill(0);
                } else {
                    unsafe {
                        std::ptr::copy_nonoverlapping(p_data, record_buf.as_mut_ptr(), byte_count);
                    }
                }

                let vol = f32::from_bits(shared.volume_bits.load(Ordering::Relaxed));
                let muted = shared.is_muted.load(Ordering::Relaxed);
                let res = convert_to_48k_stereo_f32(
                    &record_buf[..byte_count],
                    input_format,
                    &mut converted_buf,
                    vol,
                    muted,
                );
                shared.emit(&converted_buf, res.frames_written, res.peak_level, res.rms_level);
            }

            unsafe {
                let _ = capture_client.ReleaseBuffer(frames_read);
            }
        }
    }

    unsafe {
        let _ = audio_client.Stop();
    }
    shared.clear_levels();
}
