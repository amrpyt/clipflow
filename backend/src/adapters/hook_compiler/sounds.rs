//! Recorded hook sounds, built into the program. Sources: `backend/assets/sounds/CREDITS.md`.

use crate::domain::hook_intro::HookBackgroundAudioPreset;
use std::path::Path;

pub(super) struct Sound {
    file: &'static str,
    bytes: &'static [u8],
    /// Multiplier that brings the recording to a level that sits under speech.
    gain: f64,
}

macro_rules! sound {
    ($file:literal, $gain:expr) => {
        Sound {
            file: $file,
            bytes: include_bytes!(concat!("../../../assets/sounds/", $file)),
            gain: $gain,
        }
    };
}

pub(super) const HIT: Sound = sound!("hit.ogg", 0.6);
pub(super) const WHOOSH: Sound = sound!("whoosh.ogg", 0.35);

/// The looping recording behind a built-in background preset.
pub(super) fn bed(preset: HookBackgroundAudioPreset) -> Option<Sound> {
    match preset {
        HookBackgroundAudioPreset::ClockTick => Some(sound!("clock.ogg", 1.8)),
        HookBackgroundAudioPreset::Heartbeat => Some(sound!("heartbeat.ogg", 2.0)),
        HookBackgroundAudioPreset::SuspenseDrone => Some(sound!("drone.ogg", 1.2)),
        HookBackgroundAudioPreset::TensionPulse => Some(sound!("tension.ogg", 1.6)),
        HookBackgroundAudioPreset::None | HookBackgroundAudioPreset::Custom => None,
    }
}

impl Sound {
    pub(super) fn gain(&self) -> f64 {
        self.gain
    }

    /// Writes the recording into the FFmpeg working directory and returns the filter that reads it.
    pub(super) fn source(&self, dir: &Path) -> std::io::Result<String> {
        std::fs::write(dir.join(self.file), self.bytes)?;
        Ok(format!("amovie={}", self.file))
    }

    /// Like [`Sound::source`], repeating for as long as the filter graph needs.
    pub(super) fn looped_source(&self, dir: &Path) -> std::io::Result<String> {
        Ok(format!(
            "{},aloop=loop=-1:size=2000000000",
            self.source(dir)?
        ))
    }
}
