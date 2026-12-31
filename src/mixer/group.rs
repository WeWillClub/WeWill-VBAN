use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::audio::{
    amplitude_to_db, format_db, slider_to_gain_current, MeterState, TARGET_SAMPLE_RATE,
};
use crate::config::new_id;
use crate::mixer::source_model::AudioSourceModel;
use crate::network::{VbanDataType, VbanPacketBuilder, VbanSampleRate, VbanSender, HEADER_SIZE};

/// Fixed mixer frame size: 256 samples = 5.333... ms at 48 kHz.
pub const SAMPLES_PER_FRAME: usize = 256;
/// Stereo channel count.
pub const CHANNELS: usize = 2;
/// 16-bit signed PCM little-endian.
pub const BYTES_PER_SAMPLE: usize = 2;
/// Raw PCM payload bytes per packet (256 * 2 * 2 = 1024).
pub const PAYLOAD_BYTES: usize = SAMPLES_PER_FRAME * CHANNELS * BYTES_PER_SAMPLE;
/// Complete VBAN UDP packet size in bytes (28 + 1024 = 1052).
pub const TOTAL_PACKET_SIZE: usize = HEADER_SIZE + PAYLOAD_BYTES;
/// Default `AudioMixerGroup` format bit (`0x01` standard VBAN 16-bit PCM).
pub const DEFAULT_MIXER_FORMAT_BIT: u8 = VbanDataType::Int16Standard as u8;

struct GroupInner {
    packet_builder: VbanPacketBuilder,
    vban_sender: VbanSender,
    packets_per_second: f64,
    bitrate_kbps: f64,
}

/// Shared state accessed by both the real-time mixer thread and control/UI/IPC callers.
struct SharedGroupState {
    master_volume_bits: AtomicU32,
    is_muted: AtomicBool,
    is_streaming: AtomicBool,
    format_bit: AtomicU8,
    stop_flag: AtomicBool,
    sources: RwLock<Vec<Arc<AudioSourceModel>>>,
    meter: RwLock<MeterState>,
    io: Mutex<GroupInner>,
}

/// Represents an Audio Group that mixes multiple sources at 48 kHz / 256-sample frames
/// and streams 1052-byte VBAN UDP packets with high-precision pacing.
///
/// Mirrors `WeWillVBAN.Models.AudioMixerGroup`.
pub struct AudioMixerGroup {
    pub id: String,
    name: RwLock<String>,
    stream_name: RwLock<String>,
    target_ip: RwLock<String>,
    target_port: AtomicU32,
    shared: Arc<SharedGroupState>,
    mixer_thread: Mutex<Option<JoinHandle<()>>>,
}

impl AudioMixerGroup {
    pub fn new(
        id: Option<String>,
        name: impl Into<String>,
        target_ip: impl Into<String>,
        target_port: u16,
        stream_name: impl Into<String>,
        bind_local_ip: Option<String>,
    ) -> Self {
        Self::with_options(
            id,
            name,
            target_ip,
            target_port,
            stream_name,
            DEFAULT_MIXER_FORMAT_BIT,
            bind_local_ip,
            true,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn with_options(
        id: Option<String>,
        name: impl Into<String>,
        target_ip: impl Into<String>,
        target_port: u16,
        stream_name: impl Into<String>,
        format_bit: u8,
        bind_local_ip: Option<String>,
        start_thread: bool,
    ) -> Self {
        let resolved_id = match id {
            Some(s) if !s.trim().is_empty() => s,
            _ => new_id(),
        };
        let name_str = name.into();
        let target_ip_str = target_ip.into();
        let stream_name_str = stream_name.into();

        let mut packet_builder = VbanPacketBuilder::new(&stream_name_str, format_bit);
        packet_builder.sample_rate = VbanSampleRate::Hz48000;
        packet_builder.channels = CHANNELS as u8;

        let vban_sender = VbanSender::new(&target_ip_str, target_port, bind_local_ip);

        let shared = Arc::new(SharedGroupState {
            master_volume_bits: AtomicU32::new(1.0_f32.to_bits()),
            is_muted: AtomicBool::new(false),
            is_streaming: AtomicBool::new(true),
            format_bit: AtomicU8::new(format_bit),
            stop_flag: AtomicBool::new(false),
            sources: RwLock::new(Vec::new()),
            meter: RwLock::new(MeterState::new()),
            io: Mutex::new(GroupInner {
                packet_builder,
                vban_sender,
                packets_per_second: 0.0,
                bitrate_kbps: 0.0,
            }),
        });

        let group = Self {
            id: resolved_id,
            name: RwLock::new(name_str),
            stream_name: RwLock::new(stream_name_str),
            target_ip: RwLock::new(target_ip_str),
            target_port: AtomicU32::new(target_port as u32),
            shared,
            mixer_thread: Mutex::new(None),
        };

        if start_thread {
            group.start_mixer_engine();
        }
        group
    }

    pub fn start_mixer_engine(&self) {
        let Ok(mut handle_slot) = self.mixer_thread.lock() else {
            return;
        };
        if handle_slot.is_some() {
            return;
        }
        self.shared.stop_flag.store(false, Ordering::Release);
        let shared = Arc::clone(&self.shared);
        let thread_name = format!("MixerEngine_{}", self.name());
        let handle = thread::Builder::new()
            .name(thread_name)
            .spawn(move || mixer_loop(shared))
            .ok();
        *handle_slot = handle;
    }

    pub fn stop_mixer_engine(&self) {
        self.shared.stop_flag.store(true, Ordering::Release);
        if let Ok(mut handle_slot) = self.mixer_thread.lock() {
            if let Some(handle) = handle_slot.take() {
                let _ = handle.join();
            }
        }
    }

    pub fn name(&self) -> String {
        self.name.read().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn set_name(&self, name: impl Into<String>) {
        let new_name = name.into();
        if let Ok(mut guard) = self.name.write() {
            *guard = new_name.clone();
        }
        let current_stream = self.stream_name();
        if current_stream.trim().is_empty() {
            self.set_stream_name(new_name.replace(' ', "").to_ascii_lowercase());
        }
    }

    pub fn stream_name(&self) -> String {
        self.stream_name
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn set_stream_name(&self, stream_name: impl Into<String>) {
        let s = stream_name.into();
        if let Ok(mut guard) = self.stream_name.write() {
            *guard = s.clone();
        }
        if let Ok(mut io) = self.shared.io.lock() {
            io.packet_builder.set_stream_name(&s);
        }
    }

    pub fn target_ip(&self) -> String {
        self.target_ip.read().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn set_target_ip(&self, ip: impl Into<String>) {
        let ip_str = ip.into();
        if let Ok(mut guard) = self.target_ip.write() {
            *guard = ip_str.clone();
        }
        if let Ok(mut io) = self.shared.io.lock() {
            io.vban_sender.set_ip_address(ip_str);
        }
    }

    pub fn target_port(&self) -> u16 {
        self.target_port.load(Ordering::Relaxed) as u16
    }

    pub fn set_target_port(&self, port: u16) {
        self.target_port.store(port as u32, Ordering::Relaxed);
        if let Ok(mut io) = self.shared.io.lock() {
            io.vban_sender.set_port(port);
        }
    }

    pub fn update_local_bind_ip(&self, bind_ip: Option<String>) {
        if let Ok(mut io) = self.shared.io.lock() {
            io.vban_sender.set_bind_local_ip(bind_ip);
        }
    }

    #[inline]
    pub fn master_volume(&self) -> f32 {
        f32::from_bits(self.shared.master_volume_bits.load(Ordering::Relaxed))
    }

    #[inline]
    pub fn set_master_volume(&self, value: f32) {
        self.shared
            .master_volume_bits
            .store(value.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    #[inline]
    pub fn master_volume_percent(&self) -> i32 {
        (self.master_volume() * 100.0).round() as i32
    }

    #[inline]
    pub fn set_master_volume_percent(&self, percent: i32) {
        self.set_master_volume(percent as f32 / 100.0);
    }

    #[inline]
    pub fn is_muted(&self) -> bool {
        self.shared.is_muted.load(Ordering::Relaxed)
    }

    #[inline]
    pub fn set_muted(&self, muted: bool) {
        self.shared.is_muted.store(muted, Ordering::Relaxed);
    }

    #[inline]
    pub fn is_streaming(&self) -> bool {
        self.shared.is_streaming.load(Ordering::Relaxed)
    }

    #[inline]
    pub fn set_streaming(&self, streaming: bool) {
        self.shared.is_streaming.store(streaming, Ordering::Relaxed);
    }

    #[inline]
    pub fn format_bit(&self) -> u8 {
        self.shared.format_bit.load(Ordering::Relaxed)
    }

    pub fn set_format_bit(&self, bit: u8) {
        self.shared.format_bit.store(bit, Ordering::Relaxed);
        if let Ok(mut io) = self.shared.io.lock() {
            io.packet_builder.format_bit = bit;
        }
    }

    pub fn add_source(&self, source: Arc<AudioSourceModel>) {
        if let Ok(mut guard) = self.shared.sources.write() {
            guard.push(source);
        }
    }

    pub fn remove_source_by_id(&self, source_id: &str) -> Option<Arc<AudioSourceModel>> {
        let mut guard = self.shared.sources.write().ok()?;
        let pos = guard
            .iter()
            .position(|s| s.id.eq_ignore_ascii_case(source_id))?;
        Some(guard.remove(pos))
    }

    pub fn sources(&self) -> Vec<Arc<AudioSourceModel>> {
        self.shared
            .sources
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn decay_meters(&self, rms_decay_factor: f32) {
        if let Ok(mut meter) = self.shared.meter.write() {
            meter.decay(rms_decay_factor);
        }

        if let Ok(mut io) = self.shared.io.lock() {
            io.vban_sender.update_metrics();
            io.packets_per_second = io.vban_sender.packets_per_second();
            io.bitrate_kbps = io.vban_sender.bitrate_kbps();
        }

        for src in self.sources() {
            src.decay_meters(rms_decay_factor);
        }
    }

    pub fn peak_level(&self) -> f32 {
        self.shared
            .meter
            .read()
            .map(|m| m.peak_level())
            .unwrap_or(0.0)
    }

    pub fn peak_meter_level(&self) -> f32 {
        self.shared
            .meter
            .read()
            .map(|m| m.peak_meter_level())
            .unwrap_or(0.0)
    }

    pub fn peak_db(&self) -> f32 {
        amplitude_to_db(self.peak_level())
    }

    pub fn peak_db_text(&self) -> String {
        format_db(self.peak_level())
    }

    pub fn rms_level(&self) -> f32 {
        self.shared
            .meter
            .read()
            .map(|m| m.rms_level())
            .unwrap_or(0.0)
    }

    pub fn packets_per_second(&self) -> f64 {
        self.shared
            .io
            .lock()
            .map(|io| io.packets_per_second)
            .unwrap_or(0.0)
    }

    pub fn bitrate_kbps(&self) -> f64 {
        self.shared
            .io
            .lock()
            .map(|io| io.bitrate_kbps)
            .unwrap_or(0.0)
    }

    /// Processes exactly one 256-sample frame immediately (used by both the real-time loop and tests).
    pub fn process_one_frame(
        &self,
        mix_buf: &mut [f32; SAMPLES_PER_FRAME * CHANNELS],
        src_buf: &mut [f32; SAMPLES_PER_FRAME * CHANNELS],
        packet_buf: &mut [u8; TOTAL_PACKET_SIZE],
    ) {
        process_frame(&self.shared, mix_buf, src_buf, packet_buf);
    }
}

impl Drop for AudioMixerGroup {
    fn drop(&mut self) {
        self.stop_mixer_engine();
    }
}

#[cfg(windows)]
struct HighResTimer(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl HighResTimer {
    fn new() -> Option<Self> {
        use windows::Win32::System::Threading::{
            CreateWaitableTimerExW, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS,
        };
        unsafe {
            let h = CreateWaitableTimerExW(
                None,
                None,
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS.0,
            )
            .ok()?;
            if h.is_invalid() {
                return None;
            }
            Some(Self(h))
        }
    }

    fn wait_for(&self, duration: Duration) {
        use windows::Win32::System::Threading::{SetWaitableTimer, WaitForSingleObject, INFINITE};
        // Relative due time in negative 100-nanosecond units.
        let hns = -((duration.as_nanos() / 100).max(1) as i64);
        unsafe {
            if SetWaitableTimer(self.0, &hns, 0, None, None, false).is_ok() {
                let _ = WaitForSingleObject(self.0, INFINITE);
            } else {
                thread::sleep(duration);
            }
        }
    }
}

#[cfg(windows)]
impl Drop for HighResTimer {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

fn mixer_loop(shared: Arc<SharedGroupState>) {
    let mut mix_buf = [0.0_f32; SAMPLES_PER_FRAME * CHANNELS];
    let mut src_buf = [0.0_f32; SAMPLES_PER_FRAME * CHANNELS];
    let mut packet_buf = [0u8; TOTAL_PACKET_SIZE];

    let frame_duration = Duration::from_secs_f64(SAMPLES_PER_FRAME as f64 / TARGET_SAMPLE_RATE as f64);
    let max_behind = frame_duration * 5;
    let mut next_deadline = Instant::now();

    #[cfg(windows)]
    let timer = HighResTimer::new();

    while !shared.stop_flag.load(Ordering::Acquire) {
        process_frame(&shared, &mut mix_buf, &mut src_buf, &mut packet_buf);

        next_deadline += frame_duration;
        let now = Instant::now();
        if next_deadline > now {
            let remaining = next_deadline - now;
            #[cfg(windows)]
            if let Some(ref t) = timer {
                // Pure kernel wait with ~0.5 ms precision and 0% CPU busy-spin!
                t.wait_for(remaining);
                continue;
            }
            thread::sleep(remaining);
        } else if now.duration_since(next_deadline) > max_behind {
            // Behind schedule by more than 5 frames (~26.6 ms): resync to prevent burst catch-up.
            next_deadline = now;
        }
    }
}

fn process_frame(
    shared: &SharedGroupState,
    mix_buf: &mut [f32; SAMPLES_PER_FRAME * CHANNELS],
    src_buf: &mut [f32; SAMPLES_PER_FRAME * CHANNELS],
    packet_buf: &mut [u8; TOTAL_PACKET_SIZE],
) {
    mix_buf.fill(0.0);

    // 1. Mix all active unmuted sources; drain muted/zero-gain buffers to prevent latency pileup.
    if let Ok(sources) = shared.sources.read() {
        for src in sources.iter() {
            if src.is_muted() || src.volume() <= 0.0001 {
                src.ring_buffer.read_default(src_buf);
                continue;
            }
            let read = src.ring_buffer.read_default(src_buf);
            if read > 0 {
                for (dst, &s) in mix_buf[..read].iter_mut().zip(&src_buf[..read]) {
                    *dst += s;
                }
            }
        }
    }

    // 2. Apply group master volume / mute with perceptual curve, hard clip [-1.0, 1.0],
    //    and quantize to 16-bit signed PCM little-endian.
    let master_gain = if shared.is_muted.load(Ordering::Relaxed) {
        0.0
    } else {
        let slider = f32::from_bits(shared.master_volume_bits.load(Ordering::Relaxed));
        slider_to_gain_current(slider)
    };

    let mut max_peak: f32 = 0.0;
    let mut sum_squares: f64 = 0.0;
    let mut payload_offset = HEADER_SIZE;

    for &raw in mix_buf.iter() {
        let sample = (raw * master_gain).clamp(-1.0, 1.0);
        let abs = sample.abs();
        if abs > max_peak {
            max_peak = abs;
        }
        let s64 = sample as f64;
        sum_squares += s64 * s64;

        let pcm = (sample as f64 * 32767.0).round() as i16;
        let le = pcm.to_le_bytes();
        packet_buf[payload_offset] = le[0];
        packet_buf[payload_offset + 1] = le[1];
        payload_offset += 2;
    }

    let rms = (sum_squares / mix_buf.len() as f64).sqrt() as f32;
    if let Ok(meter) = shared.meter.read() {
        meter.record(max_peak, rms);
    }

    // 3. Send VBAN UDP packet if streaming is enabled.
    if shared.is_streaming.load(Ordering::Relaxed) {
        if let Ok(mut io) = shared.io.lock() {
            if io
                .packet_builder
                .write_header(packet_buf, SAMPLES_PER_FRAME)
                .is_ok()
            {
                io.vban_sender.send_packet(packet_buf);
            }
        }
    }
}
