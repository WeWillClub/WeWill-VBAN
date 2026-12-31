use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::audio::process_loopback::{CaptureSharedState, WasapiProcessLoopbackCapture};
use crate::audio::source::{AudioSource, AudioSourceType, SamplesCallback};
use crate::config::new_id;

/// Initial delay before first auto-rehook watcher tick (1.5 seconds).
pub const REHOOK_INITIAL_DELAY_MS: u64 = 1_500;
/// Repeating interval for auto-rehook watcher checks (2.0 seconds).
pub const REHOOK_INTERVAL_MS: u64 = 2_000;

/// High-level application audio source backed by WASAPI Process Loopback.
///
/// Mirrors `WeWillVBAN.Audio.ProcessAudioSource`:
/// - Automatically re-attaches when the target process restarts with a new PID.
/// - Reports `"Running (PID: {pid})"` or `"Waiting for {process_name}..."`.
pub struct ProcessAudioSource {
    id: String,
    name: String,
    process_name: String,
    process_id: Arc<AtomicU32>,
    rehook_active: Arc<AtomicBool>,
    shared: CaptureSharedState,
    capture: Mutex<Option<WasapiProcessLoopbackCapture>>,
    watcher_stop: Arc<AtomicBool>,
    watcher_thread: Mutex<Option<JoinHandle<()>>>,
}

impl ProcessAudioSource {
    pub fn new(initial_process_id: u32, process_name: impl Into<String>) -> Self {
        let raw = process_name.into();
        let resolved_proc_name = if !raw.trim().is_empty() {
            raw.clone()
        } else if initial_process_id > 0 {
            format!("PID_{initial_process_id}")
        } else {
            String::new()
        };
        let display_name = if !raw.trim().is_empty() {
            raw
        } else if initial_process_id > 0 {
            format!("Process_{initial_process_id}")
        } else {
            "Application".to_string()
        };

        Self {
            id: new_id(),
            name: display_name,
            process_name: resolved_proc_name,
            process_id: Arc::new(AtomicU32::new(initial_process_id)),
            rehook_active: Arc::new(AtomicBool::new(false)),
            shared: CaptureSharedState::new(1.0, false),
            capture: Mutex::new(None),
            watcher_stop: Arc::new(AtomicBool::new(false)),
            watcher_thread: Mutex::new(None),
        }
    }

    pub fn process_name(&self) -> &str {
        &self.process_name
    }

    pub fn status_text(&self) -> String {
        let pid = self.process_id.load(Ordering::Relaxed);
        if self.is_active() && pid > 0 {
            format!("Running (PID: {pid})")
        } else if !self.process_name.trim().is_empty() {
            format!("Waiting for {}...", self.process_name)
        } else {
            "Waiting for process...".to_string()
        }
    }

    fn attach_capture(&self, pid: u32) {
        if let Ok(mut slot) = self.capture.lock() {
            if let Some(prev) = slot.take() {
                prev.stop_recording();
            }
            self.process_id.store(pid, Ordering::Relaxed);
            let cap = WasapiProcessLoopbackCapture::new(pid, &self.name, self.shared.clone());
            cap.start_recording();
            *slot = Some(cap);
        }
    }

    fn stop_capture_only(&self) {
        if let Ok(mut slot) = self.capture.lock() {
            if let Some(prev) = slot.take() {
                prev.stop_recording();
            }
        }
        self.shared.clear_levels();
    }

    fn start_watcher(&self) {
        let Ok(mut slot) = self.watcher_thread.lock() else {
            return;
        };
        if slot.is_some() {
            return;
        }
        self.watcher_stop.store(false, Ordering::Release);

        let stop = Arc::clone(&self.watcher_stop);
        let proc_name = self.process_name.clone();
        let shared = self.shared.clone();
        let shared_pid = Arc::clone(&self.process_id);
        let rehook_active = Arc::clone(&self.rehook_active);

        let handle = thread::Builder::new()
            .name(format!("ProcessRehook_{proc_name}"))
            .spawn(move || {
                let mut active_cap: Option<WasapiProcessLoopbackCapture> = None;

                // Initial 1.5s delay before checking.
                if sleep_interruptible(&stop, REHOOK_INITIAL_DELAY_MS) {
                    return;
                }

                loop {
                    if stop.load(Ordering::Acquire) {
                        break;
                    }

                    let current_pid = shared_pid.load(Ordering::Relaxed);
                    let alive = current_pid > 0 && is_process_alive(current_pid);
                    if !alive {
                        if let Some(prev) = active_cap.take() {
                            prev.stop_recording();
                        }
                        rehook_active.store(false, Ordering::Release);
                        if !proc_name.trim().is_empty() {
                            if let Some(new_pid) = find_pid_by_name(&proc_name) {
                                shared_pid.store(new_pid, Ordering::Release);
                                let cap = WasapiProcessLoopbackCapture::new(
                                    new_pid,
                                    &proc_name,
                                    shared.clone(),
                                );
                                cap.start_recording();
                                active_cap = Some(cap);
                                rehook_active.store(true, Ordering::Release);
                            }
                        }
                    }

                    if sleep_interruptible(&stop, REHOOK_INTERVAL_MS) {
                        break;
                    }
                }

                if let Some(prev) = active_cap.take() {
                    prev.stop_recording();
                }
                rehook_active.store(false, Ordering::Release);
            })
            .ok();
        *slot = handle;
    }

    fn stop_watcher(&self) {
        self.watcher_stop.store(true, Ordering::Release);
        if let Ok(mut slot) = self.watcher_thread.lock() {
            if let Some(handle) = slot.take() {
                let _ = handle.join();
            }
        }
    }
}

impl AudioSource for ProcessAudioSource {
    fn id(&self) -> &str {
        &self.id
    }

    fn name(&self) -> String {
        self.name.clone()
    }

    fn source_type(&self) -> AudioSourceType {
        AudioSourceType::ProcessLoopback
    }

    fn process_id(&self) -> u32 {
        self.process_id.load(Ordering::Relaxed)
    }

    fn device_id(&self) -> String {
        self.status_text()
    }

    fn status_text(&self) -> String {
        ProcessAudioSource::status_text(self)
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
        self.rehook_active.load(Ordering::Acquire)
            || self
                .capture
                .lock()
                .map(|g| g.as_ref().is_some_and(WasapiProcessLoopbackCapture::is_running))
                .unwrap_or(false)
    }

    fn set_samples_callback(&self, cb: SamplesCallback) {
        if let Ok(mut guard) = self.shared.callback.write() {
            *guard = Some(cb);
        }
    }

    fn start(&self) {
        let pid = self.process_id.load(Ordering::Relaxed);
        if pid > 0 && is_process_alive(pid) {
            self.attach_capture(pid);
        } else if !self.process_name.trim().is_empty() {
            if let Some(found) = find_pid_by_name(&self.process_name) {
                self.attach_capture(found);
            }
        }
        self.start_watcher();
    }

    fn stop(&self) {
        // Signal watcher immediately before stopping capture so both wind down together.
        self.watcher_stop.store(true, Ordering::Release);
        self.stop_capture_only();
        self.stop_watcher();
    }
}

impl Drop for ProcessAudioSource {
    fn drop(&mut self) {
        self.stop();
    }
}

fn sleep_interruptible(stop: &AtomicBool, total_ms: u64) -> bool {
    let mut elapsed = 0u64;
    while elapsed < total_ms {
        if stop.load(Ordering::Acquire) {
            return true;
        }
        let step = (total_ms - elapsed).min(100);
        thread::sleep(Duration::from_millis(step));
        elapsed += step;
    }
    stop.load(Ordering::Acquire)
}

#[cfg(windows)]
fn is_process_alive(pid: u32) -> bool {
    use windows::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut exit_code: u32 = 0;
        let alive = GetExitCodeProcess(handle, &mut exit_code).is_ok()
            && exit_code == STILL_ACTIVE.0 as u32;
        let _ = CloseHandle(handle);
        alive
    }
}

#[cfg(not(windows))]
fn is_process_alive(_pid: u32) -> bool {
    false
}

#[cfg(windows)]
fn find_pid_by_name(target_name: &str) -> Option<u32> {
    use crate::audio::process_enum::get_audio_processes;
    let needle = target_name.trim().to_ascii_lowercase();
    get_audio_processes()
        .into_iter()
        .find(|p| p.process_name.to_ascii_lowercase() == needle)
        .map(|p| p.process_id)
}

#[cfg(not(windows))]
fn find_pid_by_name(_target_name: &str) -> Option<u32> {
    None
}
