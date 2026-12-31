use std::sync::atomic::{AtomicU32, AtomicU8, Ordering};

/// Floor of the OBS-style dBFS meter scale.
pub const METER_FLOOR_DB: f32 = -60.0;
/// Gain below this threshold is treated as silence.
pub const MIN_GAIN_THRESHOLD: f32 = 1e-6;
/// Peak amplitude below this threshold is treated as silence.
pub const SILENCE_PEAK_THRESHOLD: f32 = 0.00001;

/// Per-tick meter decay constants matching the reference 30 FPS (33 ms) ballistics.
pub const PEAK_DECAY_FACTOR: f32 = 0.90;
pub const METER_DECAY_STEP: f32 = 0.022;
pub const METER_SILENCE_FLOOR: f32 = 0.002;
pub const DEFAULT_RMS_DECAY_FACTOR: f32 = 0.85;

/// Perceptual volume curve modes matching `WeWillVBAN.Audio.VolumeCurveMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum VolumeCurveMode {
    Linear = 0,
    #[default]
    Quadratic = 1,
    Cubic = 2,
}

impl VolumeCurveMode {
    pub fn from_u8(value: u8) -> Self {
        match value {
            0 => Self::Linear,
            2 => Self::Cubic,
            _ => Self::Quadratic,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Linear => "Linear",
            Self::Cubic => "Cubic",
            Self::Quadratic => "Quadratic",
        }
    }
}

static CURRENT_CURVE: AtomicU8 = AtomicU8::new(VolumeCurveMode::Quadratic as u8);

/// Returns the currently active global volume curve mode.
#[inline]
pub fn current_curve() -> VolumeCurveMode {
    VolumeCurveMode::from_u8(CURRENT_CURVE.load(Ordering::Relaxed))
}

/// Sets the global volume curve mode.
#[inline]
pub fn set_current_curve(mode: VolumeCurveMode) {
    CURRENT_CURVE.store(mode as u8, Ordering::Relaxed);
}

/// Case-insensitive curve parser matching `AudioMath.ParseCurve`.
/// Accepts `"linear"`, `"cubic"`, `"obs"`, and defaults anything else to `Quadratic`.
pub fn parse_curve(name: Option<&str>) -> VolumeCurveMode {
    let Some(raw) = name else {
        return VolumeCurveMode::Quadratic;
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return VolumeCurveMode::Quadratic;
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "linear" => VolumeCurveMode::Linear,
        "cubic" | "obs" => VolumeCurveMode::Cubic,
        _ => VolumeCurveMode::Quadratic,
    }
}

/// Converts a UI slider value in `[0.0, 1.0]` into linear amplitude gain in `[0.0, 1.0]`.
#[inline]
pub fn slider_to_gain(slider: f32, mode: VolumeCurveMode) -> f32 {
    let s = slider.clamp(0.0, 1.0);
    if s <= 0.0 {
        return 0.0;
    }
    match mode {
        VolumeCurveMode::Linear => s,
        VolumeCurveMode::Cubic => s * s * s,
        VolumeCurveMode::Quadratic => s * s,
    }
}

/// Converts a UI slider value using the current global curve mode.
#[inline]
pub fn slider_to_gain_current(slider: f32) -> f32 {
    slider_to_gain(slider, current_curve())
}

/// Converts a linear amplitude gain in `[0.0, 1.0]` back into a UI slider value in `[0.0, 1.0]`.
/// Used when switching curves at runtime so audible volume remains constant.
#[inline]
pub fn gain_to_slider(gain: f32, mode: VolumeCurveMode) -> f32 {
    let g = gain.clamp(0.0, 1.0);
    if g <= 0.0 {
        return 0.0;
    }
    match mode {
        VolumeCurveMode::Linear => g,
        VolumeCurveMode::Cubic => g.powf(1.0 / 3.0),
        VolumeCurveMode::Quadratic => g.sqrt(),
    }
}

/// Converts linear amplitude peak `[0.0, 1.0]` to dBFS clamped to `[METER_FLOOR_DB, 0.0]`.
#[inline]
pub fn amplitude_to_db(linear_peak: f32) -> f32 {
    if linear_peak <= SILENCE_PEAK_THRESHOLD {
        return METER_FLOOR_DB;
    }
    let db = 20.0 * linear_peak.clamp(SILENCE_PEAK_THRESHOLD, 1.0).log10();
    db.clamp(METER_FLOOR_DB, 0.0)
}

/// Maps linear amplitude peak `[0.0, 1.0]` onto OBS-style meter fill `[0.0, 1.0]`
/// over `[-60 dB .. 0 dB]`.
#[inline]
pub fn amplitude_to_meter_level(linear_peak: f32) -> f32 {
    if linear_peak <= SILENCE_PEAK_THRESHOLD {
        return 0.0;
    }
    let db = amplitude_to_db(linear_peak);
    ((db - METER_FLOOR_DB) / -METER_FLOOR_DB).clamp(0.0, 1.0)
}

/// Formats a linear peak amplitude as a human-readable dBFS string.
pub fn format_db(linear_peak: f32) -> String {
    if linear_peak <= SILENCE_PEAK_THRESHOLD {
        return "-∞ dB".to_string();
    }
    let db = amplitude_to_db(linear_peak);
    if db <= METER_FLOOR_DB + 0.05 {
        return "-∞ dB".to_string();
    }
    format!("{db:.1} dB")
}

/// Lock-free atomic max update for `f32` peak-hold metering between audio and UI threads.
/// Stores IEEE-754 bit representation in an `AtomicU32`.
/// Assumes non-negative finite values (audio magnitudes >= 0.0).
#[inline]
pub fn update_atomic_max(target: &AtomicU32, value: f32) {
    if !value.is_finite() || value <= 0.0 {
        return;
    }
    let mut current_bits = target.load(Ordering::Relaxed);
    loop {
        let current = f32::from_bits(current_bits);
        if value <= current {
            return;
        }
        match target.compare_exchange_weak(
            current_bits,
            value.to_bits(),
            Ordering::Relaxed,
            Ordering::Relaxed,
        ) {
            Ok(_) => return,
            Err(actual) => current_bits = actual,
        }
    }
}

/// Atomically swaps an `AtomicU32` float slot with `0.0` and returns the previous value.
#[inline]
pub fn take_atomic_f32(target: &AtomicU32) -> f32 {
    f32::from_bits(target.swap(0.0_f32.to_bits(), Ordering::Relaxed))
}

/// Holds raw atomic peak/RMS accumulators and smoothed ballistic UI meter levels.
#[derive(Debug)]
pub struct MeterState {
    raw_peak: AtomicU32,
    raw_rms: AtomicU32,
    peak_level: f32,
    peak_meter_level: f32,
    rms_level: f32,
}

impl Default for MeterState {
    fn default() -> Self {
        Self::new()
    }
}

impl MeterState {
    pub const fn new() -> Self {
        Self {
            raw_peak: AtomicU32::new(0),
            raw_rms: AtomicU32::new(0),
            peak_level: 0.0,
            peak_meter_level: 0.0,
            rms_level: 0.0,
        }
    }

    /// Records a peak and RMS measurement from an audio or mixer thread (lock-free).
    #[inline]
    pub fn record(&self, peak: f32, rms: f32) {
        update_atomic_max(&self.raw_peak, peak);
        update_atomic_max(&self.raw_rms, rms);
    }

    /// Consumes pending atomic maxima and applies ballistic decay (call at ~30 FPS).
    pub fn decay(&mut self, rms_decay_factor: f32) {
        let raw_peak = take_atomic_f32(&self.raw_peak);
        let raw_meter = amplitude_to_meter_level(raw_peak);

        if raw_peak >= self.peak_level {
            self.peak_level = raw_peak;
        } else if self.peak_level > SILENCE_PEAK_THRESHOLD {
            let decayed = self.peak_level * PEAK_DECAY_FACTOR;
            self.peak_level = if decayed <= SILENCE_PEAK_THRESHOLD {
                0.0
            } else {
                decayed
            };
        } else {
            self.peak_level = 0.0;
        }

        if raw_meter >= self.peak_meter_level {
            self.peak_meter_level = raw_meter;
        } else {
            let next = self.peak_meter_level - METER_DECAY_STEP;
            self.peak_meter_level = if next > METER_SILENCE_FLOOR { next } else { 0.0 };
        }

        let raw_rms = take_atomic_f32(&self.raw_rms);
        if raw_rms > self.rms_level {
            self.rms_level = raw_rms;
        } else if self.rms_level > SILENCE_PEAK_THRESHOLD {
            self.rms_level *= rms_decay_factor;
        } else {
            self.rms_level = 0.0;
        }
    }

    #[inline]
    pub fn peak_level(&self) -> f32 {
        self.peak_level
    }

    #[inline]
    pub fn peak_meter_level(&self) -> f32 {
        self.peak_meter_level
    }

    #[inline]
    pub fn peak_db(&self) -> f32 {
        amplitude_to_db(self.peak_level)
    }

    #[inline]
    pub fn peak_db_text(&self) -> String {
        format_db(self.peak_level)
    }

    #[inline]
    pub fn rms_level(&self) -> f32 {
        self.rms_level
    }
}
