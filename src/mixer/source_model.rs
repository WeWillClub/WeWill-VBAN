use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, RwLock};

use crate::audio::{
    amplitude_to_db, current_curve, format_db, slider_to_gain, AudioRingBuffer, AudioSource,
    MeterState, DEFAULT_CAPACITY,
};
use crate::config::{new_id, AudioSourceType};

/// Runtime audio source model owning a ring buffer, volume/mute atomics,
/// optional live capture handle, and lock-free peak-hold + ballistic UI metering.
///
/// Mirrors `WeWillVBAN.Models.AudioSourceModel`.
pub struct AudioSourceModel {
    pub id: String,
    name: RwLock<String>,
    pub source_type: AudioSourceType,
    pub process_id: u32,
    device_id: RwLock<String>,
    volume_bits: AtomicU32,
    is_muted: AtomicBool,
    pub ring_buffer: Arc<AudioRingBuffer>,
    live_source: RwLock<Option<Arc<dyn AudioSource>>>,
    meter: RwLock<MeterState>,
}

impl AudioSourceModel {
    pub fn new(
        id: Option<String>,
        name: impl Into<String>,
        source_type: AudioSourceType,
        process_id: u32,
        device_id: impl Into<String>,
        volume: f32,
        is_muted: bool,
    ) -> Self {
        let resolved_id = match id {
            Some(s) if !s.trim().is_empty() => s,
            _ => new_id(),
        };
        Self {
            id: resolved_id,
            name: RwLock::new(name.into()),
            source_type,
            process_id,
            device_id: RwLock::new(device_id.into()),
            volume_bits: AtomicU32::new(volume.clamp(0.0, 1.0).to_bits()),
            is_muted: AtomicBool::new(is_muted),
            ring_buffer: Arc::new(AudioRingBuffer::new(DEFAULT_CAPACITY)),
            live_source: RwLock::new(None),
            meter: RwLock::new(MeterState::new()),
        }
    }

    pub fn name(&self) -> String {
        self.name
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn set_name(&self, name: impl Into<String>) {
        if let Ok(mut guard) = self.name.write() {
            *guard = name.into();
        }
    }

    pub fn device_id(&self) -> String {
        self.device_id
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn set_device_id(&self, device_id: impl Into<String>) {
        if let Ok(mut guard) = self.device_id.write() {
            *guard = device_id.into();
        }
    }

    /// Attaches a live capture source so volume, mute, curve, and status stay in sync.
    pub fn set_live_source(&self, source: Option<Arc<dyn AudioSource>>) {
        if let Some(ref s) = source {
            s.set_volume(slider_to_gain(self.volume(), current_curve()));
            s.set_muted(self.is_muted());
        }
        if let Ok(mut guard) = self.live_source.write() {
            *guard = source;
        }
    }

    /// Re-applies perceptual curve gain to the attached live capture source.
    pub fn apply_effective_gain(&self) {
        if let Ok(guard) = self.live_source.read() {
            if let Some(ref src) = *guard {
                src.set_volume(slider_to_gain(self.volume(), current_curve()));
            }
        }
    }

    pub fn status_text(&self) -> String {
        if let Ok(guard) = self.live_source.read() {
            if let Some(ref src) = *guard {
                return src.status_text();
            }
        }
        self.device_id()
    }

    #[inline]
    pub fn volume(&self) -> f32 {
        f32::from_bits(self.volume_bits.load(Ordering::Relaxed))
    }

    #[inline]
    pub fn set_volume(&self, value: f32) {
        let clamped = value.clamp(0.0, 1.0);
        self.volume_bits.store(clamped.to_bits(), Ordering::Relaxed);
        self.apply_effective_gain();
    }

    #[inline]
    pub fn volume_percent(&self) -> i32 {
        (self.volume() * 100.0).round() as i32
    }

    #[inline]
    pub fn set_volume_percent(&self, percent: i32) {
        self.set_volume(percent as f32 / 100.0);
    }

    #[inline]
    pub fn is_muted(&self) -> bool {
        self.is_muted.load(Ordering::Relaxed)
    }

    #[inline]
    pub fn set_muted(&self, muted: bool) {
        self.is_muted.store(muted, Ordering::Relaxed);
        if let Ok(guard) = self.live_source.read() {
            if let Some(ref src) = *guard {
                src.set_muted(muted);
            }
        }
    }

    /// Pushes converted 48 kHz stereo samples into the ring buffer and updates atomic peak-hold.
    pub fn push_samples(&self, stereo_samples: &[f32], peak: f32, rms: f32) {
        self.ring_buffer.write(stereo_samples);
        if let Ok(guard) = self.meter.read() {
            guard.record(peak, rms);
        }
    }

    /// Consumes pending atomic peaks and applies ballistic decay (call at ~30 FPS).
    pub fn decay_meters(&self, rms_decay_factor: f32) {
        if let Ok(mut guard) = self.meter.write() {
            guard.decay(rms_decay_factor);
        }
    }

    pub fn peak_level(&self) -> f32 {
        self.meter.read().map(|m| m.peak_level()).unwrap_or(0.0)
    }

    pub fn peak_meter_level(&self) -> f32 {
        self.meter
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
        self.meter.read().map(|m| m.rms_level()).unwrap_or(0.0)
    }
}
