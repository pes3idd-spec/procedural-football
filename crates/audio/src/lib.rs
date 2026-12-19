#![forbid(unsafe_code)]
//! Procedural sound effects and an optional low-level Windows output stream.
//!
//! Every sound is synthesized as a short oscillator; no audio files are loaded.

#[cfg(target_os = "windows")]
use std::f32::consts::TAU;

/// Procedurally synthesized game sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    /// Short low-frequency boot impact.
    Kick,
    /// Small ball bounce.
    Bounce,
    /// Metallic goal-frame ring.
    Post,
    /// Short referee whistle.
    Whistle,
    /// Goal celebration swell.
    Goal,
    /// Quiet menu confirmation.
    Ui,
}

impl Sound {
    #[cfg(any(target_os = "windows", test))]
    fn parameters(self) -> (f32, f32, f32) {
        match self {
            Self::Kick => (115.0, 0.11, 0.42),
            Self::Bounce => (260.0, 0.08, 0.24),
            Self::Post => (760.0, 0.34, 0.28),
            Self::Whistle => (1450.0, 0.65, 0.22),
            Self::Goal => (340.0, 1.4, 0.35),
            Self::Ui => (660.0, 0.055, 0.11),
        }
    }
}

/// Synthesizer facade; missing or unavailable output devices disable playback cleanly.
pub struct AudioEngine {
    #[cfg(target_os = "windows")]
    backend: Option<WindowsAudio>,
}

impl AudioEngine {
    /// Opens the system's default output when available, otherwise creates a silent engine.
    pub fn new() -> Self {
        Self {
            #[cfg(target_os = "windows")]
            backend: WindowsAudio::open(),
        }
    }

    /// Returns whether a live output stream is available.
    pub fn is_available(&self) -> bool {
        #[cfg(target_os = "windows")]
        {
            self.backend.is_some()
        }
        #[cfg(not(target_os = "windows"))]
        {
            false
        }
    }

    /// Plays a synthesized effect with left/right pan in `[-1, 1]`.
    pub fn play(&self, sound: Sound, pan: f32) {
        #[cfg(target_os = "windows")]
        if let Some(backend) = &self.backend {
            backend.trigger(sound, pan);
        }
        #[cfg(not(target_os = "windows"))]
        let _ = (sound, pan);
    }
}

impl Default for AudioEngine {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(target_os = "windows")]
struct Voice {
    frequency: f32,
    phase: f32,
    remaining: u32,
    total: u32,
    amplitude: f32,
    pan: f32,
}

#[cfg(target_os = "windows")]
impl Default for Voice {
    fn default() -> Self {
        Self {
            frequency: 0.0,
            phase: 0.0,
            remaining: 0,
            total: 1,
            amplitude: 0.0,
            pan: 0.0,
        }
    }
}

#[cfg(target_os = "windows")]
struct Synth {
    sample_rate: f32,
    channels: usize,
    voices: [Voice; 16],
    cursor: usize,
    master: f32,
}

#[cfg(target_os = "windows")]
impl Synth {
    fn new(sample_rate: u32, channels: u16) -> Self {
        Self {
            sample_rate: sample_rate.max(1) as f32,
            channels: channels.max(1) as usize,
            voices: std::array::from_fn(|_| Voice::default()),
            cursor: 0,
            master: 0.8,
        }
    }

    fn trigger(&mut self, sound: Sound, pan: f32) {
        let (frequency, seconds, amplitude) = sound.parameters();
        let total = (self.sample_rate * seconds).max(1.0) as u32;
        self.voices[self.cursor] = Voice {
            frequency,
            phase: 0.0,
            remaining: total,
            total,
            amplitude,
            pan: pan.clamp(-1.0, 1.0),
        };
        self.cursor = (self.cursor + 1) % self.voices.len();
    }

    fn stereo_sample(&mut self) -> [f32; 2] {
        let mut left = 0.0;
        let mut right = 0.0;
        for voice in &mut self.voices {
            if voice.remaining == 0 {
                continue;
            }
            let progress = 1.0 - voice.remaining as f32 / voice.total as f32;
            let envelope = (1.0 - progress).powf(0.65);
            let fundamental = voice.phase.sin();
            let overtone = (voice.phase * 2.7).sin() * 0.16;
            let sample = (fundamental + overtone) * voice.amplitude * envelope;
            let angle = (voice.pan + 1.0) * std::f32::consts::FRAC_PI_4;
            left += sample * angle.cos();
            right += sample * angle.sin();
            voice.phase = (voice.phase + TAU * voice.frequency / self.sample_rate).rem_euclid(TAU);
            voice.remaining -= 1;
        }
        let limiter = |sample: f32| (sample * self.master).tanh();
        [limiter(left), limiter(right)]
    }
}

#[cfg(target_os = "windows")]
struct WindowsAudio {
    synth: std::sync::Arc<std::sync::Mutex<Synth>>,
    _stream: cpal::Stream,
}

#[cfg(target_os = "windows")]
impl WindowsAudio {
    fn open() -> Option<Self> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        let host = cpal::default_host();
        let device = host.default_output_device()?;
        let supported = device.default_output_config().ok()?;
        let sample_format = supported.sample_format();
        let config: cpal::StreamConfig = supported.into();
        let synth = std::sync::Arc::new(std::sync::Mutex::new(Synth::new(
            config.sample_rate.0,
            config.channels,
        )));
        let stream = match sample_format {
            cpal::SampleFormat::F32 => {
                let output = synth.clone();
                device
                    .build_output_stream(
                        &config,
                        move |data: &mut [f32], _| fill_f32(data, config.channels, &output),
                        |error| log::warn!("audio stream error: {error}"),
                        None,
                    )
                    .ok()?
            }
            cpal::SampleFormat::I16 => {
                let output = synth.clone();
                device
                    .build_output_stream(
                        &config,
                        move |data: &mut [i16], _| fill_i16(data, config.channels, &output),
                        |error| log::warn!("audio stream error: {error}"),
                        None,
                    )
                    .ok()?
            }
            cpal::SampleFormat::U16 => {
                let output = synth.clone();
                device
                    .build_output_stream(
                        &config,
                        move |data: &mut [u16], _| fill_u16(data, config.channels, &output),
                        |error| log::warn!("audio stream error: {error}"),
                        None,
                    )
                    .ok()?
            }
            _ => return None,
        };
        stream.play().ok()?;
        Some(Self {
            synth,
            _stream: stream,
        })
    }

    fn trigger(&self, sound: Sound, pan: f32) {
        if let Ok(mut synth) = self.synth.lock() {
            synth.trigger(sound, pan);
        }
    }
}

#[cfg(target_os = "windows")]
fn fill_f32(data: &mut [f32], channels: u16, synth: &std::sync::Arc<std::sync::Mutex<Synth>>) {
    fill_samples(data, channels, synth, |sample| sample);
}

#[cfg(target_os = "windows")]
fn fill_i16(data: &mut [i16], channels: u16, synth: &std::sync::Arc<std::sync::Mutex<Synth>>) {
    fill_samples(data, channels, synth, |sample| {
        (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16
    });
}

#[cfg(target_os = "windows")]
fn fill_u16(data: &mut [u16], channels: u16, synth: &std::sync::Arc<std::sync::Mutex<Synth>>) {
    fill_samples(data, channels, synth, |sample| {
        ((sample.clamp(-1.0, 1.0) * 0.5 + 0.5) * u16::MAX as f32) as u16
    });
}

#[cfg(target_os = "windows")]
fn fill_samples<T: Copy>(
    data: &mut [T],
    channels: u16,
    synth: &std::sync::Arc<std::sync::Mutex<Synth>>,
    convert: impl Fn(f32) -> T,
) {
    let channel_count = channels.max(1) as usize;
    if let Ok(mut synth) = synth.lock() {
        for frame in data.chunks_mut(channel_count) {
            let sample = synth.stereo_sample();
            for (index, channel) in frame.iter_mut().enumerate() {
                *channel = convert(if index == 0 { sample[0] } else { sample[1] });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effects_have_finite_positive_parameters() {
        for sound in [
            Sound::Kick,
            Sound::Bounce,
            Sound::Post,
            Sound::Whistle,
            Sound::Goal,
            Sound::Ui,
        ] {
            let (frequency, duration, amplitude) = sound.parameters();
            assert!(frequency.is_finite() && frequency > 0.0);
            assert!(duration.is_finite() && duration > 0.0);
            assert!(amplitude.is_finite() && (0.0..=1.0).contains(&amplitude));
        }
    }

    #[test]
    fn device_absence_is_non_fatal() {
        let audio = AudioEngine::new();
        audio.play(Sound::Kick, 0.0);
    }
}
