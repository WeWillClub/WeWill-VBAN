use crate::audio::math::MIN_GAIN_THRESHOLD;

/// Standard target sample rate for the internal mixer and VBAN stream.
pub const TARGET_SAMPLE_RATE: u32 = 48_000;
/// Standard target channel count (stereo).
pub const TARGET_CHANNELS: usize = 2;

/// Encoding format of incoming raw audio bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputEncoding {
    /// 32-bit IEEE floating-point PCM.
    Float32,
    /// 16-bit signed integer PCM (little-endian).
    Int16,
    /// 24-bit signed integer PCM (little-endian, packed 3 bytes).
    Int24,
    /// 32-bit signed integer PCM (little-endian).
    Int32,
}

/// Description of the raw source audio buffer format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputFormat {
    pub sample_rate: u32,
    pub channels: usize,
    pub encoding: InputEncoding,
    /// Bytes per frame across all channels. If `0`, computed from `encoding * channels`.
    pub block_align: usize,
}

impl InputFormat {
    pub const fn bytes_per_sample(&self) -> usize {
        match self.encoding {
            InputEncoding::Int16 => 2,
            InputEncoding::Int24 => 3,
            InputEncoding::Int32 | InputEncoding::Float32 => 4,
        }
    }

    pub fn effective_block_align(&self) -> usize {
        if self.block_align > 0 {
            self.block_align
        } else {
            self.bytes_per_sample() * self.channels
        }
    }
}

/// Output summary produced by [`convert_to_48k_stereo_f32`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ConvertResult {
    /// Number of stereo frames written to `output_buffer` (`frames * 2` floats).
    pub frames_written: usize,
    /// Clamped post-volume peak amplitude in `[0.0, 1.0]`.
    pub peak_level: f32,
    /// Post-volume RMS amplitude.
    pub rms_level: f32,
}

/// Converts raw incoming PCM/IEEE-float bytes into 48 kHz stereo `f32` samples with volume scaling
/// and peak/RMS metering. Performs zero heap allocations.
pub fn convert_to_48k_stereo_f32(
    input_bytes: &[u8],
    source_format: InputFormat,
    output_buffer: &mut [f32],
    volume: f32,
    is_muted: bool,
) -> ConvertResult {
    if is_muted
        || volume <= MIN_GAIN_THRESHOLD
        || input_bytes.is_empty()
        || source_format.sample_rate == 0
        || source_format.channels == 0
        || output_buffer.len() < TARGET_CHANNELS
    {
        output_buffer.fill(0.0);
        return ConvertResult::default();
    }

    let block_align = source_format.effective_block_align();
    if block_align == 0 {
        output_buffer.fill(0.0);
        return ConvertResult::default();
    }

    let src_frames = input_bytes.len() / block_align;
    if src_frames == 0 {
        return ConvertResult::default();
    }

    // Fast path: already 48 kHz stereo IEEE float32 (tight 4-byte block).
    if source_format.sample_rate == TARGET_SAMPLE_RATE
        && source_format.channels == TARGET_CHANNELS
        && source_format.encoding == InputEncoding::Float32
        && block_align == TARGET_CHANNELS * 4
    {
        let max_samples = (src_frames * TARGET_CHANNELS).min(output_buffer.len());
        let samples = max_samples - (max_samples % TARGET_CHANNELS);
        let mut max_peak: f32 = 0.0;
        let mut sum_squares: f64 = 0.0;

        for (i, dst) in output_buffer[..samples].iter_mut().enumerate() {
            let off = i * 4;
            let raw = f32::from_le_bytes([
                input_bytes[off],
                input_bytes[off + 1],
                input_bytes[off + 2],
                input_bytes[off + 3],
            ]);
            let sample = raw * volume;
            *dst = sample;

            let abs = sample.abs();
            if abs > max_peak {
                max_peak = abs;
            }
            let s64 = sample as f64;
            sum_squares += s64 * s64;
        }

        let rms = if samples > 0 {
            (sum_squares / samples as f64).sqrt() as f32
        } else {
            0.0
        };

        return ConvertResult {
            frames_written: samples / TARGET_CHANNELS,
            peak_level: max_peak.clamp(0.0, 1.0),
            rms_level: rms,
        };
    }

    // General path: decode Int16/Int24/Int32/Float32 and nearest-index resample to 48 kHz stereo.
    let ratio = TARGET_SAMPLE_RATE as f64 / source_format.sample_rate as f64;
    let max_dst_frames = output_buffer.len() / TARGET_CHANNELS;
    let dst_frames = ((src_frames as f64 * ratio).round() as usize).min(max_dst_frames);

    if dst_frames == 0 {
        return ConvertResult::default();
    }

    let src_channels = source_format.channels;
    let mut max_peak: f32 = 0.0;
    let mut sum_squares: f64 = 0.0;

    for dst_frame in 0..dst_frames {
        let mut src_idx = (dst_frame as f64 / ratio) as usize;
        if src_idx >= src_frames {
            src_idx = src_frames - 1;
        }

        let offset = src_idx * block_align;
        let (mut left, mut right) = match source_format.encoding {
            InputEncoding::Float32 => {
                let l = read_f32_le(input_bytes, offset);
                let r = if src_channels == 1 {
                    l
                } else {
                    read_f32_le(input_bytes, offset + 4)
                };
                (l, r)
            }
            InputEncoding::Int16 => {
                let l = read_i16_le(input_bytes, offset) as f32 / 32768.0;
                let r = if src_channels == 1 {
                    l
                } else {
                    read_i16_le(input_bytes, offset + 2) as f32 / 32768.0
                };
                (l, r)
            }
            InputEncoding::Int24 => {
                let l = decode_i24_le(input_bytes, offset) as f32 / 8_388_608.0;
                let r = if src_channels == 1 {
                    l
                } else {
                    decode_i24_le(input_bytes, offset + 3) as f32 / 8_388_608.0
                };
                (l, r)
            }
            InputEncoding::Int32 => {
                let l = read_i32_le(input_bytes, offset) as f32 / 2_147_483_648.0;
                let r = if src_channels == 1 {
                    l
                } else {
                    read_i32_le(input_bytes, offset + 4) as f32 / 2_147_483_648.0
                };
                (l, r)
            }
        };

        left *= volume;
        right *= volume;

        let out_idx = dst_frame * TARGET_CHANNELS;
        output_buffer[out_idx] = left;
        output_buffer[out_idx + 1] = right;

        let abs_l = left.abs();
        let abs_r = right.abs();
        if abs_l > max_peak {
            max_peak = abs_l;
        }
        if abs_r > max_peak {
            max_peak = abs_r;
        }

        let l64 = left as f64;
        let r64 = right as f64;
        sum_squares += l64 * l64 + r64 * r64;
    }

    let total_samples = dst_frames * TARGET_CHANNELS;
    let rms = (sum_squares / total_samples as f64).sqrt() as f32;

    ConvertResult {
        frames_written: dst_frames,
        peak_level: max_peak.clamp(0.0, 1.0),
        rms_level: rms,
    }
}

#[inline]
fn read_f32_le(buf: &[u8], offset: usize) -> f32 {
    if let Some(bytes) = buf.get(offset..offset + 4) {
        f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
    } else {
        0.0
    }
}

#[inline]
fn read_i16_le(buf: &[u8], offset: usize) -> i16 {
    if let Some(bytes) = buf.get(offset..offset + 2) {
        i16::from_le_bytes([bytes[0], bytes[1]])
    } else {
        0
    }
}

#[inline]
fn read_i32_le(buf: &[u8], offset: usize) -> i32 {
    if let Some(bytes) = buf.get(offset..offset + 4) {
        i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
    } else {
        0
    }
}

#[inline]
fn decode_i24_le(buf: &[u8], offset: usize) -> i32 {
    let Some(bytes) = buf.get(offset..offset + 3) else {
        return 0;
    };
    let mut val = (bytes[0] as i32) | ((bytes[1] as i32) << 8) | ((bytes[2] as i32) << 16);
    if (val & 0x0080_0000) != 0 {
        val |= !0x00FF_FFFF; // Sign extension
    }
    val
}
