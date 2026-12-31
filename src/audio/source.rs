use std::sync::Arc;

pub use crate::config::AudioSourceType;

/// Delivered to source consumers when converted 48 kHz stereo `f32` samples are ready.
pub type SamplesCallback = Arc<dyn Fn(&[f32], usize, f32, f32) + Send + Sync + 'static>;

/// Common trait implemented by all audio capture backends (`ProcessLoopback`, `SystemAudio`, `Microphone`).
///
/// Mirrors `WeWillVBAN.Audio.IAudioSource`.
pub trait AudioSource: Send + Sync {
    fn id(&self) -> &str;
    fn name(&self) -> String;
    fn source_type(&self) -> AudioSourceType;
    fn process_id(&self) -> u32;
    fn device_id(&self) -> String;
    fn status_text(&self) -> String {
        self.device_id()
    }

    fn volume(&self) -> f32;
    fn set_volume(&self, volume: f32);

    fn is_muted(&self) -> bool;
    fn set_muted(&self, muted: bool);

    fn peak_level(&self) -> f32;
    fn rms_level(&self) -> f32;
    fn is_active(&self) -> bool;

    fn set_samples_callback(&self, cb: SamplesCallback);

    fn start(&self);
    fn stop(&self);
}
