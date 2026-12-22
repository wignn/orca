use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const SAMPLE_RATE: u32 = 22_050;
const NUM_CHANNELS: u16 = 1;
const BITS_PER_SAMPLE: u16 = 16;
const ALERT_NOTE_SAMPLES: usize = 2_646; // ~120ms per note -> ~240ms total

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SynthSound {
    CommandClick,
    TickUp,
    TickDown,
    OrderFill,
    AlertChime,
}

impl SynthSound {
    fn throttle_slot(self) -> usize {
        match self {
            Self::CommandClick => 0,
            Self::TickUp | Self::TickDown => 1,
            Self::OrderFill => 2,
            Self::AlertChime => 3,
        }
    }

    fn min_interval(self) -> Duration {
        match self {
            Self::CommandClick => Duration::from_millis(45),
            Self::TickUp | Self::TickDown => Duration::from_millis(140),
            Self::OrderFill | Self::AlertChime => Duration::from_millis(120),
        }
    }
}

fn push_wav_header(wav: &mut Vec<u8>, total_samples: usize) {
    let data_bytes = (total_samples * 2) as u32;
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&NUM_CHANNELS.to_le_bytes());
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    let byte_rate = SAMPLE_RATE * u32::from(NUM_CHANNELS) * u32::from(BITS_PER_SAMPLE) / 8;
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    let block_align = NUM_CHANNELS * BITS_PER_SAMPLE / 8;
    wav.extend_from_slice(&block_align.to_le_bytes());
    wav.extend_from_slice(&BITS_PER_SAMPLE.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
}

fn push_pcm_sample(wav: &mut Vec<u8>, value: f32) {
    let sample = (value * f32::from(i16::MAX))
        .clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16;
    wav.extend_from_slice(&sample.to_le_bytes());
}

/// Synthesizes a smooth 16-bit mono 22,050 Hz PCM WAV clip in memory for `sound`.
pub fn synthesize_sound_wav(sound: SynthSound, volume: f32) -> Vec<u8> {
    let gain = if volume.is_finite() {
        volume.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let tau = 2.0 * std::f32::consts::PI;

    match sound {
        SynthSound::CommandClick => {
            let total_samples = 617; // ~28ms
            let mut wav = Vec::with_capacity(44 + total_samples * 2);
            push_wav_header(&mut wav, total_samples);
            let mut phase = 0.0_f32;
            for idx in 0..total_samples {
                let progress = idx as f32 / (total_samples - 1) as f32;
                let t = idx as f32 / SAMPLE_RATE as f32;
                let freq = 1450.0 + (880.0 - 1450.0) * progress;
                phase += tau * freq / SAMPLE_RATE as f32;
                let attack = (idx as f32 / 24.0).min(1.0);
                let decay = (-t * 110.0).exp();
                let tail = ((total_samples - 1 - idx) as f32 / 60.0).clamp(0.0, 1.0);
                push_pcm_sample(&mut wav, phase.sin() * attack * decay * tail * gain * 0.32);
            }
            wav
        }
        SynthSound::TickUp | SynthSound::TickDown => {
            let total_samples = 485; // ~22ms
            let freq = match sound {
                SynthSound::TickUp => 1760.0_f32,
                _ => 1175.0_f32,
            };
            let mut wav = Vec::with_capacity(44 + total_samples * 2);
            push_wav_header(&mut wav, total_samples);
            for idx in 0..total_samples {
                let t = idx as f32 / SAMPLE_RATE as f32;
                let attack = (idx as f32 / 20.0).min(1.0);
                let decay = (-t * 120.0).exp();
                let tail = ((total_samples - 1 - idx) as f32 / 55.0).clamp(0.0, 1.0);
                push_pcm_sample(
                    &mut wav,
                    (tau * freq * t).sin() * attack * decay * tail * gain * 0.22,
                );
            }
            wav
        }
        SynthSound::OrderFill => {
            const NOTE_SAMPLES: usize = 1_544; // ~70ms per note -> ~210ms total
            const NOTES: [f32; 3] = [659.25, 880.0, 1318.5];
            let total_samples = NOTE_SAMPLES * NOTES.len();
            let mut wav = Vec::with_capacity(44 + total_samples * 2);
            push_wav_header(&mut wav, total_samples);
            for idx in 0..total_samples {
                let note_idx = idx / NOTE_SAMPLES;
                let local_idx = idx % NOTE_SAMPLES;
                let freq = NOTES[note_idx];
                let t_note = local_idx as f32 / SAMPLE_RATE as f32;
                let attack = (local_idx as f32 / 90.0).min(1.0);
                let decay = (-t_note * 18.0).exp();
                let tail = ((NOTE_SAMPLES - 1 - local_idx) as f32 / 140.0).clamp(0.0, 1.0);
                push_pcm_sample(
                    &mut wav,
                    (tau * freq * t_note).sin() * attack * decay * tail * gain * 0.38,
                );
            }
            wav
        }
        SynthSound::AlertChime => {
            let total_samples = ALERT_NOTE_SAMPLES * 2;
            let mut wav = Vec::with_capacity(44 + total_samples * 2);
            push_wav_header(&mut wav, total_samples);
            for idx in 0..total_samples {
                let (freq, local_idx) = if idx < ALERT_NOTE_SAMPLES {
                    (880.0_f32, idx)
                } else {
                    (1318.5_f32, idx - ALERT_NOTE_SAMPLES)
                };
                let t_note = local_idx as f32 / SAMPLE_RATE as f32;
                let attack = (local_idx as f32 / 140.0).min(1.0);
                let decay = (-t_note * 14.0).exp();
                let tail = ((ALERT_NOTE_SAMPLES - 1 - local_idx) as f32 / 180.0).clamp(0.0, 1.0);
                push_pcm_sample(
                    &mut wav,
                    (tau * freq * t_note).sin() * attack * decay * tail * gain * 0.42,
                );
            }
            wav
        }
    }
}

fn allow_play(sound: SynthSound, now: Instant) -> bool {
    static LAST_PLAYED: OnceLock<Mutex<[Option<Instant>; 4]>> = OnceLock::new();
    let lock = LAST_PLAYED.get_or_init(|| Mutex::new([None; 4]));
    let Ok(mut slots) = lock.lock() else {
        return false;
    };
    let slot = sound.throttle_slot();
    if let Some(prev) = slots[slot] {
        if now.duration_since(prev) < sound.min_interval() {
            return false;
        }
    }
    slots[slot] = Some(now);
    true
}

#[cfg(all(target_os = "windows", not(test)))]
fn audio_sender() -> Option<&'static std::sync::mpsc::SyncSender<(SynthSound, f32)>> {
    static SENDER: OnceLock<Option<std::sync::mpsc::SyncSender<(SynthSound, f32)>>> =
        OnceLock::new();
    SENDER
        .get_or_init(|| {
            let (tx, rx) = std::sync::mpsc::sync_channel::<(SynthSound, f32)>(2);
            std::thread::Builder::new()
                .name("orca-audio-synth".to_string())
                .spawn(move || {
                    #[link(name = "winmm")]
                    extern "system" {
                        fn PlaySoundA(
                            psz_sound: *const u8,
                            hmod: *mut std::ffi::c_void,
                            fdw_sound: u32,
                        ) -> i32;
                    }
                    const SND_NODEFAULT: u32 = 0x0002;
                    const SND_MEMORY: u32 = 0x0004;
                    while let Ok((sound, volume)) = rx.recv() {
                        let wav = synthesize_sound_wav(sound, volume);
                        // SAFETY: `wav` stays alive on this worker thread for the synchronous `PlaySoundA` call.
                        unsafe {
                            PlaySoundA(
                                wav.as_ptr(),
                                std::ptr::null_mut(),
                                SND_MEMORY | SND_NODEFAULT,
                            );
                        }
                    }
                })
                .ok()?;
            Some(tx)
        })
        .as_ref()
}

/// Plays a synthesized acoustic feedback clip on a single persistent worker thread
/// without blocking the UI (no-op in tests and non-Windows hosts).
pub fn play_sound(sound: SynthSound, volume: f32) {
    if cfg!(test) || !volume.is_finite() || volume <= 0.0 {
        return;
    }
    if !allow_play(sound, Instant::now()) {
        return;
    }

    #[cfg(all(target_os = "windows", not(test)))]
    if let Some(tx) = audio_sender() {
        let _ = tx.try_send((sound, volume));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peak_abs_sample(wav: &[u8]) -> u16 {
        wav[44..]
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs())
            .max()
            .unwrap_or(0)
    }

    #[test]
    fn synthesize_sound_wav_builds_valid_headers_and_scales_volume() {
        let all = [
            SynthSound::CommandClick,
            SynthSound::TickUp,
            SynthSound::TickDown,
            SynthSound::OrderFill,
            SynthSound::AlertChime,
        ];

        for sound in all {
            let silent = synthesize_sound_wav(sound, 0.0);
            let audible = synthesize_sound_wav(sound, 0.6);
            assert_eq!(silent.len(), audible.len());
            assert_eq!(&audible[0..4], b"RIFF");
            assert_eq!(&audible[8..12], b"WAVE");
            assert_eq!(&audible[12..16], b"fmt ");
            assert_eq!(&audible[36..40], b"data");
            let data_len = u32::from_le_bytes([audible[40], audible[41], audible[42], audible[43]]);
            assert_eq!(data_len as usize, audible.len() - 44);
            assert_eq!(peak_abs_sample(&silent), 0);
            assert!(
                peak_abs_sample(&audible) > 1_000,
                "expected non-zero audible peak for {sound:?}"
            );
        }

        let click_len = synthesize_sound_wav(SynthSound::CommandClick, 0.5).len();
        let tick_len = synthesize_sound_wav(SynthSound::TickUp, 0.5).len();
        let fill_len = synthesize_sound_wav(SynthSound::OrderFill, 0.5).len();
        let chime_len = synthesize_sound_wav(SynthSound::AlertChime, 0.5).len();
        assert_ne!(click_len, fill_len);
        assert_ne!(fill_len, chime_len);
        assert!(tick_len < click_len && click_len < fill_len && fill_len < chime_len);
    }
}
