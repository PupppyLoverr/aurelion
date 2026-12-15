use std::path::{Path, PathBuf};
use std::process::Command;

use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VoiceActivity {
    pub rms: f32,
    pub active: bool,
}

#[derive(Debug, Clone)]
pub struct EnergyVad {
    threshold: f32,
    release_frames: usize,
    quiet_frames: usize,
    active: bool,
}

impl EnergyVad {
    pub fn new(threshold: f32, release_frames: usize) -> Self {
        Self {
            threshold: threshold.clamp(0.0, 1.0),
            release_frames: release_frames.max(1),
            quiet_frames: 0,
            active: false,
        }
    }

    pub fn process(&mut self, samples: &[f32]) -> VoiceActivity {
        let rms = if samples.is_empty() {
            0.0
        } else {
            (samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32)
                .sqrt()
        };
        if rms >= self.threshold {
            self.active = true;
            self.quiet_frames = 0;
        } else if self.active {
            self.quiet_frames += 1;
            if self.quiet_frames >= self.release_frames {
                self.active = false;
                self.quiet_frames = 0;
            }
        }
        VoiceActivity {
            rms,
            active: self.active,
        }
    }
}

impl Default for EnergyVad {
    fn default() -> Self {
        Self::new(0.018, 8)
    }
}

#[derive(Debug, Error)]
pub enum TranscriptionError {
    #[error("audio file does not exist: {0}")]
    MissingAudio(PathBuf),
    #[error("model file does not exist: {0}")]
    MissingModel(PathBuf),
    #[error("failed to start whisper-cli: {0}")]
    Launch(#[from] std::io::Error),
    #[error("whisper-cli failed: {0}")]
    Process(String),
}

#[derive(Debug, Clone)]
pub struct LocalWhisper {
    binary: PathBuf,
    model: PathBuf,
    language: String,
}

impl LocalWhisper {
    pub fn new(binary: impl Into<PathBuf>, model: impl Into<PathBuf>) -> Self {
        Self {
            binary: binary.into(),
            model: model.into(),
            language: "en".into(),
        }
    }

    pub fn with_language(mut self, language: impl Into<String>) -> Self {
        self.language = language.into();
        self
    }

    pub fn transcribe(&self, audio: impl AsRef<Path>) -> Result<String, TranscriptionError> {
        let audio = audio.as_ref();
        if !audio.exists() {
            return Err(TranscriptionError::MissingAudio(audio.into()));
        }
        if !self.model.exists() {
            return Err(TranscriptionError::MissingModel(self.model.clone()));
        }
        let output = Command::new(&self.binary)
            .args([
                "--model",
                self.model.to_string_lossy().as_ref(),
                "--file",
                audio.to_string_lossy().as_ref(),
                "--language",
                &self.language,
                "--no-timestamps",
                "--no-prints",
            ])
            .output()?;
        if !output.status.success() {
            return Err(TranscriptionError::Process(
                String::from_utf8_lossy(&output.stderr).trim().to_string(),
            ));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }
}

#[derive(Debug, Error)]
pub enum SpeechError {
    #[error("speech text cannot be empty")]
    EmptyText,
    #[error("failed to launch local speech engine: {0}")]
    Launch(#[from] std::io::Error),
    #[error("local speech engine failed: {0}")]
    Process(String),
}

#[derive(Debug, Clone, Default)]
pub struct LocalSpeaker {
    pub voice: Option<String>,
    pub rate: Option<u16>,
}

impl LocalSpeaker {
    pub fn speak(&self, text: &str) -> Result<(), SpeechError> {
        if text.trim().is_empty() {
            return Err(SpeechError::EmptyText);
        }
        let mut command = platform_speech_command(text, self.voice.as_deref(), self.rate);
        let output = command.output()?;
        if output.status.success() {
            Ok(())
        } else {
            Err(SpeechError::Process(
                String::from_utf8_lossy(&output.stderr).trim().to_string(),
            ))
        }
    }
}

#[cfg(target_os = "macos")]
fn platform_speech_command(text: &str, voice: Option<&str>, rate: Option<u16>) -> Command {
    let mut command = Command::new("say");
    if let Some(voice) = voice {
        command.args(["-v", voice]);
    }
    if let Some(rate) = rate {
        command.args(["-r", &rate.to_string()]);
    }
    command.arg(text);
    command
}

#[cfg(target_os = "linux")]
fn platform_speech_command(text: &str, voice: Option<&str>, rate: Option<u16>) -> Command {
    let mut command = Command::new("espeak-ng");
    if let Some(voice) = voice {
        command.args(["-v", voice]);
    }
    if let Some(rate) = rate {
        command.args(["-s", &rate.to_string()]);
    }
    command.arg(text);
    command
}

#[cfg(target_os = "windows")]
fn platform_speech_command(text: &str, _voice: Option<&str>, rate: Option<u16>) -> Command {
    let rate = rate
        .map_or(0, |value| (i32::from(value) - 180) / 18)
        .clamp(-10, 10);
    let escaped = text.replace('\'', "''");
    let script = format!(
        "Add-Type -AssemblyName System.Speech; $s=New-Object System.Speech.Synthesis.SpeechSynthesizer; $s.Rate={rate}; $s.Speak('{escaped}')"
    );
    let mut command = Command::new("powershell");
    command.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vad_holds_activity_through_short_pauses() {
        let mut vad = EnergyVad::new(0.1, 2);
        assert!(vad.process(&[0.2, -0.2]).active);
        assert!(vad.process(&[0.0, 0.0]).active);
        assert!(!vad.process(&[0.0, 0.0]).active);
    }

    #[test]
    fn missing_audio_fails_before_launching_process() {
        let whisper = LocalWhisper::new("whisper-cli", "model.bin");
        assert!(matches!(
            whisper.transcribe("missing.wav"),
            Err(TranscriptionError::MissingAudio(_))
        ));
    }

    #[test]
    fn empty_speech_is_rejected() {
        assert!(matches!(
            LocalSpeaker::default().speak("  "),
            Err(SpeechError::EmptyText)
        ));
    }
}
