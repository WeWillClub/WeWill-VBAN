use thiserror::Error;

/// Fixed VBAN header length in bytes.
pub const HEADER_SIZE: usize = 28;
/// Default samples per frame (5.333 ms at 48 kHz).
pub const DEFAULT_SAMPLES_PER_FRAME: usize = 256;
/// Default channel count (stereo).
pub const DEFAULT_CHANNELS: u8 = 2;
/// Magic header bytes `"VBAN"`.
const MAGIC_BYTES: [u8; 4] = *b"VBAN";
/// Maximum ASCII stream name length stored in bytes `8..24`.
const STREAM_NAME_LEN: usize = 16;

#[derive(Debug, Error)]
pub enum VbanError {
    #[error("packet buffer too small for VBAN header: got {actual} bytes, need at least {HEADER_SIZE}")]
    BufferTooSmall { actual: usize },
    #[error("invalid sample count {0}; VBAN supports 1..=256 samples per frame")]
    InvalidSampleCount(usize),
    #[error("invalid channel count {0}; VBAN supports 1..=256 channels")]
    InvalidChannelCount(u8),
}

/// VBAN sample-rate index values matching `WeWillVBAN.Network.VbanSampleRate`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum VbanSampleRate {
    Hz6000 = 0,
    Hz12000 = 1,
    Hz24000 = 2,
    #[default]
    Hz48000 = 3,
    Hz96000 = 4,
    Hz192000 = 5,
    Hz384000 = 6,

    Hz8000 = 7,
    Hz16000 = 8,
    Hz32000 = 9,
    Hz64000 = 10,
    Hz128000 = 11,
    Hz256000 = 12,
    Hz512000 = 13,

    Hz11025 = 14,
    Hz22050 = 15,
    Hz44100 = 16,
    Hz88200 = 17,
    Hz176400 = 18,
    Hz352800 = 19,
    Hz705600 = 20,
}

/// VBAN audio data format bits matching `WeWillVBAN.Network.VbanDataType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum VbanDataType {
    Byte = 0x00,
    #[default]
    Int16Standard = 0x01,
    Int24 = 0x02,
    Int32 = 0x03,
    Float32 = 0x04,
    Float64 = 0x05,
    /// Legacy/alternate 16-bit PCM flag often used in Voicemeeter/OBS configs.
    Int16Alt = 0x10,
}

/// Constructs compliant 28-byte VBAN headers with an incrementing little-endian frame counter.
#[derive(Debug, Clone)]
pub struct VbanPacketBuilder {
    frame_counter: u32,
    stream_name: String,
    stream_name_bytes: [u8; STREAM_NAME_LEN],
    pub sample_rate: VbanSampleRate,
    pub channels: u8,
    pub format_bit: u8,
}

impl Default for VbanPacketBuilder {
    fn default() -> Self {
        Self::new("AudioStream", VbanDataType::Int16Standard as u8)
    }
}

impl VbanPacketBuilder {
    pub fn new(stream_name: &str, format_bit: u8) -> Self {
        let mut builder = Self {
            frame_counter: 0,
            stream_name: String::new(),
            stream_name_bytes: [0u8; STREAM_NAME_LEN],
            sample_rate: VbanSampleRate::Hz48000,
            channels: DEFAULT_CHANNELS,
            format_bit,
        };
        builder.set_stream_name(stream_name);
        builder
    }

    pub fn stream_name(&self) -> &str {
        &self.stream_name
    }

    /// Updates the stream name and pre-encodes the 16-byte null-padded ASCII header field.
    pub fn set_stream_name(&mut self, name: &str) {
        let normalized = if name.is_empty() { "Stream" } else { name };
        self.stream_name = normalized.to_string();
        self.stream_name_bytes.fill(0);
        let bytes = normalized.as_bytes();
        let copy_len = bytes.len().min(STREAM_NAME_LEN);
        for (i, &b) in bytes[..copy_len].iter().enumerate() {
            // Keep strictly ASCII matching Encoding.ASCII.GetBytes (non-ASCII -> '?').
            self.stream_name_bytes[i] = if b.is_ascii() { b } else { b'?' };
        }
    }

    /// Writes the 28-byte VBAN header into `packet_buffer[0..28]` without allocating.
    pub fn write_header(
        &mut self,
        packet_buffer: &mut [u8],
        sample_count: usize,
    ) -> Result<u32, VbanError> {
        if packet_buffer.len() < HEADER_SIZE {
            return Err(VbanError::BufferTooSmall {
                actual: packet_buffer.len(),
            });
        }
        if sample_count == 0 || sample_count > 256 {
            return Err(VbanError::InvalidSampleCount(sample_count));
        }
        if self.channels == 0 {
            return Err(VbanError::InvalidChannelCount(self.channels));
        }

        // 0..4: Magic "VBAN"
        packet_buffer[0..4].copy_from_slice(&MAGIC_BYTES);

        // 4: Sub-protocol (0x00 = Audio) | sample rate index (bits 0..4)
        let sub_protocol: u8 = 0x00;
        packet_buffer[4] = sub_protocol | ((self.sample_rate as u8) & 0x1F);

        // 5: Samples per frame - 1 (e.g. 256 - 1 = 255 / 0xFF)
        packet_buffer[5] = (sample_count - 1) as u8;

        // 6: Channels - 1 (e.g. 2 - 1 = 1)
        packet_buffer[6] = self.channels - 1;

        // 7: Data format (0x01 standard 16-bit PCM, 0x10 alt/legacy)
        packet_buffer[7] = self.format_bit;

        // 8..24: Stream name (16 bytes, ASCII, null-padded)
        packet_buffer[8..24].copy_from_slice(&self.stream_name_bytes);

        // 24..28: 32-bit frame counter (little-endian, wrapping)
        let frame = self.frame_counter;
        self.frame_counter = self.frame_counter.wrapping_add(1);
        packet_buffer[24..28].copy_from_slice(&frame.to_le_bytes());

        Ok(frame)
    }

    /// Returns the next frame counter value without advancing it.
    pub fn current_frame_counter(&self) -> u32 {
        self.frame_counter
    }

    /// Resets the frame counter to `0`.
    pub fn reset_counter(&mut self) {
        self.frame_counter = 0;
    }
}
