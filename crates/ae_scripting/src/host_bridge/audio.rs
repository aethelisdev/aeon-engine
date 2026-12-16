// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Backend-agnostic runtime audio channel commands, capacity-retaining cache, and write-through
//! shadow helpers (`Rule 17.1`).

pub mod cache;
pub mod context;
pub mod types;

#[cfg(test)]
mod tests;

pub use cache::{AudioReadCache, AudioWriteShadow, resolve_audio_channel_playing};
pub use types::{
    AudioScriptCommand, audio_channel_hash, sanitize_audio_pitch, sanitize_audio_volume,
};
