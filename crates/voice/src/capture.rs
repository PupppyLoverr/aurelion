use std::fs::File;
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use thiserror::Error;

use crate::EnergyVad;

#[derive(Debug, Error)]
pub enum CaptureAudioError {
    #[error("no default audio input device found")]
    NoInputDevice,
    #[error("audio device configuration error: {0}")]
    Config(String),
    #[error("audio stream error: {0}")]
    Stream(String),
    #[error("failed to write WAV file: {0}")]
    Io(#[from] io::Error),
}

pub fn resample_to_16k_mono(samples: &[f32], src_rate: u32, channels: u16) -> Vec<f32> {
    if samples.is_empty() || src_rate == 0 || channels == 0 {
        return Vec::new();
    }
    let ch = usize::from(channels);
    let mono: Vec<f32> = samples
        .chunks(ch)
        .map(|frame| frame.iter().sum::<f32>() / frame.len() as f32)
        .collect();
    if src_rate == 16_000 {
        return mono;
    }
    let ratio = f64::from(src_rate) / 16_000.0;
    let out_len = ((mono.len() as f64) / ratio).round() as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let src_pos = i as f64 * ratio;
        let idx = (src_pos as usize).min(mono.len() - 1);
        out.push(mono[idx]);
    }
    out
}

pub fn write_pcm16_wav(
    path: impl AsRef<Path>,
    sample_rate: u32,
    samples: &[f32],
) -> io::Result<()> {
    let mut file = File::create(path)?;
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    file.write_all(b"RIFF")?;
    file.write_all(&riff_size.to_le_bytes())?;
    file.write_all(b"WAVE")?;
    file.write_all(b"fmt ")?;
    file.write_all(&16u32.to_le_bytes())?;
    file.write_all(&1u16.to_le_bytes())?; // PCM
    file.write_all(&1u16.to_le_bytes())?; // mono
    file.write_all(&sample_rate.to_le_bytes())?;
    file.write_all(&(sample_rate * 2).to_le_bytes())?;
    file.write_all(&2u16.to_le_bytes())?;
    file.write_all(&16u16.to_le_bytes())?;
    file.write_all(b"data")?;
    file.write_all(&data_bytes.to_le_bytes())?;
    for &sample in samples {
        let clamped = sample.clamp(-1.0, 1.0);
        let pcm = (clamped * 32_767.0) as i16;
        file.write_all(&pcm.to_le_bytes())?;
    }
    Ok(())
}

/// Captures live microphone audio via `cpal` until `max_duration` elapses or
/// `EnergyVad` detects speech followed by silence. Returns 16 kHz mono samples.
pub fn record_utterance(
    max_duration: Duration,
    stop_flag: Option<Arc<AtomicBool>>,
) -> Result<Vec<f32>, CaptureAudioError> {
    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or(CaptureAudioError::NoInputDevice)?;
    let config = device
        .default_input_config()
        .map_err(|err| CaptureAudioError::Config(err.to_string()))?;
    let sample_rate = config.sample_rate().0;
    let channels = config.channels();

    let buffer: Arc<Mutex<Vec<f32>>> = Arc::new(Mutex::new(Vec::new()));
    let vad = Arc::new(Mutex::new(EnergyVad::default()));
    let saw_speech = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicBool::new(false));

    let buf_cb = Arc::clone(&buffer);
    let vad_cb = Arc::clone(&vad);
    let saw_cb = Arc::clone(&saw_speech);
    let done_cb = Arc::clone(&done);

    let err_fn = |err| eprintln!("aurelion audio input error: {err}");
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => device.build_input_stream(
            &config.into(),
            move |data: &[f32], _| {
                if done_cb.load(Ordering::Relaxed) {
                    return;
                }
                if let Ok(mut guard) = buf_cb.lock() {
                    guard.extend_from_slice(data);
                }
                if let Ok(mut v) = vad_cb.lock() {
                    let act = v.process(data);
                    if act.active {
                        saw_cb.store(true, Ordering::Relaxed);
                    } else if saw_cb.load(Ordering::Relaxed) {
                        done_cb.store(true, Ordering::Relaxed);
                    }
                }
            },
            err_fn,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_input_stream(
            &config.into(),
            move |data: &[i16], _| {
                if done_cb.load(Ordering::Relaxed) {
                    return;
                }
                let converted: Vec<f32> = data.iter().map(|&s| f32::from(s) / 32_768.0).collect();
                if let Ok(mut guard) = buf_cb.lock() {
                    guard.extend_from_slice(&converted);
                }
                if let Ok(mut v) = vad_cb.lock() {
                    let act = v.process(&converted);
                    if act.active {
                        saw_cb.store(true, Ordering::Relaxed);
                    } else if saw_cb.load(Ordering::Relaxed) {
                        done_cb.store(true, Ordering::Relaxed);
                    }
                }
            },
            err_fn,
            None,
        ),
        other => {
            return Err(CaptureAudioError::Config(format!(
                "unsupported sample format: {other:?}"
            )));
        }
    }
    .map_err(|err| CaptureAudioError::Stream(err.to_string()))?;

    stream
        .play()
        .map_err(|err| CaptureAudioError::Stream(err.to_string()))?;

    let started = std::time::Instant::now();
    while started.elapsed() < max_duration {
        if done.load(Ordering::Relaxed) {
            break;
        }
        if let Some(flag) = &stop_flag
            && flag.load(Ordering::Relaxed)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    drop(stream);

    let raw = buffer.lock().map(|guard| guard.clone()).unwrap_or_default();
    Ok(resample_to_16k_mono(&raw, sample_rate, channels))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resamples_stereo_48k_to_mono_16k_and_writes_wav() {
        let stereo_48k = vec![0.25_f32; 48_000 * 2 / 10]; // 100ms stereo
        let mono_16k = resample_to_16k_mono(&stereo_48k, 48_000, 2);
        assert_eq!(mono_16k.len(), 1_600);
        let tmp = std::env::temp_dir().join("aurelion_test_voice.wav");
        write_pcm16_wav(&tmp, 16_000, &mono_16k).unwrap();
        let meta = std::fs::metadata(&tmp).unwrap();
        assert_eq!(meta.len(), 44 + (1_600 * 2));
        let _ = std::fs::remove_file(&tmp);
    }
}
