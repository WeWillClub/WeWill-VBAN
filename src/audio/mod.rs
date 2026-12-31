pub mod converter;
pub mod math;
pub mod mic_capture;
pub mod native;
pub mod process_enum;
pub mod process_loopback;
pub mod process_source;
pub mod ring_buffer;
pub mod source;
pub mod system_capture;

pub use converter::{
    convert_to_48k_stereo_f32, ConvertResult, InputEncoding, InputFormat, TARGET_CHANNELS,
    TARGET_SAMPLE_RATE,
};
pub use math::{
    amplitude_to_db, amplitude_to_meter_level, current_curve, format_db, gain_to_slider,
    parse_curve, set_current_curve, slider_to_gain, slider_to_gain_current, update_atomic_max,
    MeterState, VolumeCurveMode, METER_FLOOR_DB, MIN_GAIN_THRESHOLD, SILENCE_PEAK_THRESHOLD,
};
pub use mic_capture::MicrophoneCapture;
pub use native::{list_audio_endpoints, AudioDeviceInfo};
pub use process_enum::{get_audio_processes, sort_audio_processes, ProcessAudioInfo};
pub use process_loopback::WasapiProcessLoopbackCapture;
pub use process_source::ProcessAudioSource;
pub use ring_buffer::{AudioRingBuffer, DEFAULT_CAPACITY, DEFAULT_MAX_LATENCY_SAMPLES};
pub use source::{AudioSource, AudioSourceType, SamplesCallback};
pub use system_capture::SystemAudioCapture;
