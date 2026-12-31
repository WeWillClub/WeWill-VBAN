use std::sync::Arc;

use wewill_vban::audio::{
    amplitude_to_db, gain_to_slider, parse_curve, slider_to_gain, AudioRingBuffer, VolumeCurveMode,
};
use wewill_vban::mixer::{
    AudioMixerGroup, AudioSourceModel, BYTES_PER_SAMPLE, CHANNELS, SAMPLES_PER_FRAME,
    TOTAL_PACKET_SIZE,
};
use wewill_vban::network::{VbanPacketBuilder, VbanSampleRate, HEADER_SIZE};

#[test]
fn vban_packet_header_matches_spec() {
    let mut builder = VbanPacketBuilder::new("game_stream_over_16_chars", 0x10);
    builder.sample_rate = VbanSampleRate::Hz48000;
    builder.channels = 2;

    let mut buf = [0u8; TOTAL_PACKET_SIZE];
    builder.write_header(&mut buf, SAMPLES_PER_FRAME).unwrap();

    assert_eq!(&buf[0..4], b"VBAN");
    assert_eq!(buf[4], 3); // 48000 Hz
    assert_eq!(buf[5], (SAMPLES_PER_FRAME - 1) as u8);
    assert_eq!(buf[6], 1); // stereo - 1
    assert_eq!(buf[7], 0x10);
    assert_eq!(&buf[8..24], b"game_stream_over");
    assert_eq!(u32::from_le_bytes([buf[24], buf[25], buf[26], buf[27]]), 0);

    builder.write_header(&mut buf, SAMPLES_PER_FRAME).unwrap();
    assert_eq!(u32::from_le_bytes([buf[24], buf[25], buf[26], buf[27]]), 1);
    assert_eq!(TOTAL_PACKET_SIZE, HEADER_SIZE + SAMPLES_PER_FRAME * CHANNELS * BYTES_PER_SAMPLE);
}

#[test]
fn volume_curves_round_trip() {
    for curve in [VolumeCurveMode::Linear, VolumeCurveMode::Quadratic, VolumeCurveMode::Cubic] {
        for &slider in &[0.0_f32, 0.1, 0.25, 0.5, 0.75, 1.0] {
            let gain = slider_to_gain(slider, curve);
            let back = gain_to_slider(gain, curve);
            assert!(
                (slider - back).abs() < 1e-4,
                "curve={curve:?} slider={slider} gain={gain} back={back}"
            );
        }
    }
    assert_eq!(parse_curve(Some("cubic")), VolumeCurveMode::Cubic);
    assert_eq!(parse_curve(Some("quadratic")), VolumeCurveMode::Quadratic);
    assert_eq!(parse_curve(Some("linear")), VolumeCurveMode::Linear);
    assert!(amplitude_to_db(0.0) <= -60.0);
    assert!((amplitude_to_db(1.0) - 0.0).abs() < 1e-3);
}

#[test]
fn mixer_drains_muted_sources_and_clips_to_i16() {
    let group = AudioMixerGroup::with_options(
        Some("g1".to_string()),
        "Test",
        "127.0.0.1",
        6980,
        "test",
        0x10,
        None,
        false,
    );
    group.set_streaming(false);

    let loud_src = Arc::new(AudioSourceModel::new(
        Some("s1".to_string()),
        "Loud",
        wewill_vban::config::AudioSourceType::SystemAudio,
        0,
        "",
        1.0,
        false,
    ));
    let muted_src = Arc::new(AudioSourceModel::new(
        Some("s2".to_string()),
        "Muted",
        wewill_vban::config::AudioSourceType::SystemAudio,
        0,
        "",
        1.0,
        true,
    ));

    let loud_samples = vec![1.5_f32; SAMPLES_PER_FRAME * CHANNELS];
    let muted_samples = vec![0.8_f32; SAMPLES_PER_FRAME * CHANNELS];
    loud_src.push_samples(&loud_samples, 1.0, 0.9);
    muted_src.push_samples(&muted_samples, 0.8, 0.7);

    group.add_source(loud_src);
    group.add_source(Arc::clone(&muted_src));

    let mut mix_buf = [0.0_f32; SAMPLES_PER_FRAME * CHANNELS];
    let mut src_buf = [0.0_f32; SAMPLES_PER_FRAME * CHANNELS];
    let mut packet_buf = [0u8; TOTAL_PACKET_SIZE];
    group.process_one_frame(&mut mix_buf, &mut src_buf, &mut packet_buf);

    // Muted source ring buffer must be drained so unmuting never bursts stale audio.
    assert_eq!(muted_src.ring_buffer.available_read(), 0);
    // Clipped 1.5 -> 1.0 -> i16::MAX (32767).
    let first_sample = i16::from_le_bytes([packet_buf[HEADER_SIZE], packet_buf[HEADER_SIZE + 1]]);
    assert_eq!(first_sample, 32767);
}

#[test]
fn ring_buffer_clear_drops_buffered_audio_lock_free() {
    let rb = AudioRingBuffer::new(64);
    rb.write(&[1.0, 2.0, 3.0, 4.0]);
    rb.clear();
    let mut dst = [5.0_f32; 4];
    assert_eq!(rb.read(&mut dst, 64), 0);
    assert_eq!(dst, [0.0, 0.0, 0.0, 0.0]);
}

#[test]
fn import_parses_csharp_pascal_case_int_enum_with_bom() {
    let json = "\u{FEFF}{\"StartWithWindows\":true,\"Theme\":\"Dark\",\"VolumeCurve\":\"Quadratic\",\"Groups\":[{\"Id\":\"g1\",\"Name\":\"mic\",\"MasterVolume\":0.5,\"TargetIp\":\"192.168.10.14\",\"TargetPort\":6980,\"StreamName\":\"mic\",\"IsStreaming\":true,\"FormatBit\":1,\"Sources\":[{\"Id\":\"s1\",\"Name\":\"Default Microphone\",\"SourceType\":2,\"ProcessId\":0,\"DeviceId\":\"default\",\"Volume\":1.0,\"IsMuted\":false}]}]}";
    let cfg = wewill_vban::config::parse_config_str(json).unwrap();
    assert_eq!(cfg.groups.len(), 1);
    assert_eq!(cfg.groups[0].name, "mic");
    assert_eq!(cfg.groups[0].target_ip, "192.168.10.14");
    assert_eq!(
        cfg.groups[0].sources[0].source_type,
        wewill_vban::config::AudioSourceType::Microphone
    );
    // Serializes back as C#-compatible PascalCase + integer SourceType.
    let out = serde_json::to_string(&cfg).unwrap();
    assert!(out.contains("\"Groups\""));
    assert!(out.contains("\"SourceType\":2"));
}

#[test]
fn import_parses_legacy_rust_camel_case_string_enum() {
    let json = r#"{"volumeCurve":"Cubic","groups":[{"id":"g1","name":"Sys","sources":[{"id":"s1","name":"System","sourceType":"SystemAudio","volume":0.8}]}]}"#;
    let cfg = wewill_vban::config::parse_config_str(json).unwrap();
    assert_eq!(cfg.volume_curve, "Cubic");
    assert_eq!(
        cfg.groups[0].sources[0].source_type,
        wewill_vban::config::AudioSourceType::SystemAudio
    );
}
