use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::{self, JoinHandle};

use crate::audio::converter::{convert_to_48k_stereo_f32, TARGET_CHANNELS, TARGET_SAMPLE_RATE};
use crate::audio::source::SamplesCallback;

/// Shared atomic controls passed into the real-time capture thread.
#[derive(Clone)]
pub struct CaptureSharedState {
    pub stop_flag: Arc<AtomicBool>,
    pub volume_bits: Arc<AtomicU32>,
    pub is_muted: Arc<AtomicBool>,
    pub peak_bits: Arc<AtomicU32>,
    pub rms_bits: Arc<AtomicU32>,
    pub callback: Arc<RwLock<Option<SamplesCallback>>>,
}

impl CaptureSharedState {
    pub fn new(volume: f32, is_muted: bool) -> Self {
        Self {
            stop_flag: Arc::new(AtomicBool::new(false)),
            volume_bits: Arc::new(AtomicU32::new(volume.clamp(0.0, 1.0).to_bits())),
            is_muted: Arc::new(AtomicBool::new(is_muted)),
            peak_bits: Arc::new(AtomicU32::new(0)),
            rms_bits: Arc::new(AtomicU32::new(0)),
            callback: Arc::new(RwLock::new(None)),
        }
    }

    pub fn emit(&self, converted: &[f32], frames: usize, peak: f32, rms: f32) {
        self.peak_bits.store(peak.to_bits(), Ordering::Relaxed);
        self.rms_bits.store(rms.to_bits(), Ordering::Relaxed);
        if frames > 0 {
            if let Ok(guard) = self.callback.read() {
                if let Some(cb) = guard.as_ref() {
                    cb(&converted[..frames * TARGET_CHANNELS], frames, peak, rms);
                }
            }
        }
    }

    pub fn clear_levels(&self) {
        self.peak_bits.store(0, Ordering::Relaxed);
        self.rms_bits.store(0, Ordering::Relaxed);
    }
}

/// Low-level WASAPI Process Loopback capture engine (`VAD\Process_Loopback`).
///
/// Mirrors `WeWillVBAN.Audio.WasapiProcessLoopbackCapture`:
/// - `GetMixFormat` with `E_NOTIMPL` fallback to default render endpoint, then 48 kHz stereo `f32`.
/// - 50 ms (`500_000` HNS) shared-mode buffer with `LOOPBACK | EVENTCALLBACK`.
/// - Event-driven capture thread with `AUDCLNT_BUFFERFLAGS_SILENT` zeroing.
pub struct WasapiProcessLoopbackCapture {
    pub process_id: u32,
    pub process_name: String,
    shared: CaptureSharedState,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl WasapiProcessLoopbackCapture {
    pub fn new(process_id: u32, process_name: impl Into<String>, shared: CaptureSharedState) -> Self {
        let name = process_name.into();
        let resolved = if name.trim().is_empty() {
            format!("PID_{process_id}")
        } else {
            name
        };
        Self {
            process_id,
            process_name: resolved,
            shared,
            thread: Mutex::new(None),
        }
    }

    pub fn is_running(&self) -> bool {
        self.thread
            .lock()
            .map(|g| g.is_some())
            .unwrap_or(false)
    }

    pub fn start_recording(&self) {
        let Ok(mut slot) = self.thread.lock() else {
            return;
        };
        if slot.is_some() {
            return;
        }
        self.shared.stop_flag.store(false, Ordering::Release);

        let pid = self.process_id;
        let name = self.process_name.clone();
        let shared = self.shared.clone();

        let handle = thread::Builder::new()
            .name(format!("ProcessLoopbackCapture_{name}_{pid}"))
            .spawn(move || {
                #[cfg(windows)]
                capture_loop_windows(pid, shared);
                #[cfg(not(windows))]
                {
                    let _ = (pid, shared);
                }
            })
            .ok();
        *slot = handle;
    }

    pub fn stop_recording(&self) {
        self.shared.stop_flag.store(true, Ordering::Release);
        if let Ok(mut slot) = self.thread.lock() {
            if let Some(handle) = slot.take() {
                let _ = handle.join();
            }
        }
        self.shared.clear_levels();
    }
}

impl Drop for WasapiProcessLoopbackCapture {
    fn drop(&mut self) {
        self.stop_recording();
    }
}

#[cfg(windows)]
fn capture_loop_windows(process_id: u32, shared: CaptureSharedState) {
    use windows::Win32::Media::Audio::{
        IAudioCaptureClient, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK, WAVEFORMATEX,
    };

    use crate::audio::native::{
        activate_process_loopback, copy_and_free_wave_format, default_render_mix_format,
        fallback_48k_stereo_f32_bytes, parse_wave_format, WinEvent,
        PROCESS_LOOPBACK_ACTIVATION_TIMEOUT_MS,
    };

    let Ok(audio_client) =
        activate_process_loopback(process_id, true, PROCESS_LOOPBACK_ACTIVATION_TIMEOUT_MS)
    else {
        shared.clear_levels();
        return;
    };

    // Query mix format; virtual process loopback may return E_NOTIMPL -> fallback.
    // SAFETY: Standard WASAPI GetMixFormat call.
    let fmt_bytes = unsafe {
        audio_client
            .GetMixFormat()
            .ok()
            .and_then(|p| copy_and_free_wave_format(p))
    }
    .or_else(default_render_mix_format)
    .unwrap_or_else(fallback_48k_stereo_f32_bytes);

    let input_format = parse_wave_format(&fmt_bytes);
    let block_align = input_format.effective_block_align();

    let buffer_duration_hns: i64 = 500_000; // 50 ms low-latency buffer
    let stream_flags = AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK;

    // SAFETY: `fmt_bytes` stays alive for Initialize; flags match WASAPI process loopback spec.
    let init_res = unsafe {
        audio_client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            stream_flags,
            buffer_duration_hns,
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

    // SAFETY: Valid event handle kept alive until after `audio_client.Stop()`.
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

            let got = unsafe {
                capture_client.GetBuffer(&mut p_data, &mut frames_read, &mut flags, None, None)
            };
            if got.is_err() {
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
                    // SAFETY: WASAPI guarantees `byte_count` readable bytes at `p_data` until ReleaseBuffer.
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
