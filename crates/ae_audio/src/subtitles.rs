// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Time-synchronized subtitle and closed-caption track model ([`SubtitleCue`], [`SubtitleTrack`])
//! with deterministic overlap lookup and zero-dependency SubRip (`.srt`) import/export.

use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

/// Single timed dialogue subtitle or descriptive sound-effect caption cue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubtitleCue {
    /// Deterministic cue identifier within its owning [`SubtitleTrack`].
    pub id: u32,
    /// Cue start timestamp in seconds (`>= 0.0`).
    pub start_sec: f32,
    /// Cue end timestamp in seconds (`> start_sec`).
    pub end_sec: f32,
    /// Optional speaker label displayed alongside dialogue text.
    pub speaker: Option<String>,
    /// Caption text displayed while playback time lies in `[start_sec, end_sec)`.
    pub text: String,
    /// Optional non-speech audio descriptor tag (e.g. `"door_slam"`).
    pub sound_tag: Option<String>,
}

/// Ordered collection of [`SubtitleCue`] entries synchronized against audio playback time.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SubtitleTrack {
    /// BCP-47 language tag (e.g. `"en-US"`, `"tr-TR"`).
    pub language: String,
    /// Cues maintained strictly sorted by `(start_sec, end_sec, id)`.
    pub cues: Vec<SubtitleCue>,
}

impl SubtitleTrack {
    /// Creates an empty subtitle track tagged with `language`.
    #[must_use]
    pub fn new(language: impl Into<String>) -> Self {
        Self {
            language: language.into(),
            cues: Vec::new(),
        }
    }

    /// Validates and inserts `cue` in deterministic `(start_sec, end_sec, id)` order.
    ///
    /// Rejects blank text, non-finite timestamps, negative start times, or `end_sec <= start_sec`.
    pub fn add_cue(&mut self, cue: SubtitleCue) -> Result<(), String> {
        if !cue.start_sec.is_finite() || !cue.end_sec.is_finite() {
            return Err("Subtitle cue timestamps must be finite".to_string());
        }
        if cue.start_sec < 0.0 || cue.end_sec <= cue.start_sec {
            return Err("Subtitle cue must satisfy 0.0 <= start_sec < end_sec".to_string());
        }
        if cue.text.trim().is_empty() {
            return Err("Subtitle cue text cannot be empty".to_string());
        }
        self.cues.push(cue);
        self.cues.sort_by(|a, b| {
            a.start_sec
                .total_cmp(&b.start_sec)
                .then_with(|| a.end_sec.total_cmp(&b.end_sec))
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(())
    }

    /// Collects all active cues spanning `time_sec` (`start_sec <= time_sec < end_sec`) into
    /// reusable buffer `out` without allocating when capacity is warm.
    ///
    /// Non-finite or negative `time_sec` clears `out` cleanly.
    pub fn active_cues_into<'a>(&'a self, time_sec: f32, out: &mut Vec<&'a SubtitleCue>) {
        out.clear();
        if !time_sec.is_finite() || time_sec < 0.0 {
            return;
        }
        for cue in &self.cues {
            if cue.start_sec > time_sec {
                break;
            }
            if time_sec < cue.end_sec {
                out.push(cue);
            }
        }
    }

    /// Convenience wrapper returning all active cues at `time_sec`.
    #[must_use]
    pub fn active_cues_at(&self, time_sec: f32) -> Vec<&SubtitleCue> {
        let mut out = Vec::new();
        self.active_cues_into(time_sec, &mut out);
        out
    }

    /// Exports this track in standard SubRip (`.srt`) format.
    #[must_use]
    pub fn to_srt(&self) -> String {
        let mut out = String::new();
        for (idx, cue) in self.cues.iter().enumerate() {
            let _ = writeln!(
                out,
                "{}\n{} --> {}",
                idx + 1,
                format_srt_timestamp(cue.start_sec),
                format_srt_timestamp(cue.end_sec)
            );
            if let Some(speaker) = cue.speaker.as_deref() {
                let _ = writeln!(out, "{speaker}: {}", cue.text);
            } else {
                let _ = writeln!(out, "{}", cue.text);
            }
            out.push('\n');
        }
        out
    }

    /// Parses a SubRip (`.srt`) text document into a validated [`SubtitleTrack`].
    ///
    /// Supports CRLF/LF line endings and multi-line cue text.
    pub fn from_srt(language: impl Into<String>, srt: &str) -> Result<Self, String> {
        let mut track = Self::new(language);
        let normalized = srt.replace("\r\n", "\n");
        for block in normalized.split("\n\n") {
            let lines: Vec<&str> = block
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect();
            if lines.is_empty() {
                continue;
            }
            let (id, timing_idx) = if lines.len() >= 2 && lines[0].contains("-->") {
                ((track.cues.len() as u32) + 1, 0)
            } else if lines.len() >= 2 {
                let parsed_id = lines[0]
                    .parse::<u32>()
                    .map_err(|_| format!("Invalid SRT cue index '{}'", lines[0]))?;
                (parsed_id, 1)
            } else {
                return Err("Incomplete SRT cue block".to_string());
            };
            let timing_line = lines
                .get(timing_idx)
                .ok_or_else(|| "Missing SRT timing line".to_string())?;
            let (start_sec, end_sec) = parse_srt_timing_line(timing_line)?;
            let text_lines = &lines[timing_idx + 1..];
            if text_lines.is_empty() {
                return Err(format!("SRT cue {id} has no caption text"));
            }
            track.add_cue(SubtitleCue {
                id,
                start_sec,
                end_sec,
                speaker: None,
                text: text_lines.join("\n"),
                sound_tag: None,
            })?;
        }
        Ok(track)
    }
}

fn format_srt_timestamp(seconds: f32) -> String {
    let total_ms = (seconds.max(0.0) as f64 * 1000.0).round() as u64;
    let ms = total_ms % 1000;
    let total_s = total_ms / 1000;
    let s = total_s % 60;
    let total_m = total_s / 60;
    let m = total_m % 60;
    let h = total_m / 60;
    format!("{h:02}:{m:02}:{s:02},{ms:03}")
}

fn parse_srt_timing_line(line: &str) -> Result<(f32, f32), String> {
    let (start_s, end_s) = line
        .split_once("-->")
        .ok_or_else(|| format!("Invalid SRT timing separator in '{line}'"))?;
    Ok((
        parse_srt_timestamp(start_s.trim())?,
        parse_srt_timestamp(end_s.trim())?,
    ))
}

fn parse_srt_timestamp(raw: &str) -> Result<f32, String> {
    let (hms, ms_str) = raw
        .split_once(',')
        .ok_or_else(|| format!("Missing millisecond comma in SRT timestamp '{raw}'"))?;
    let mut parts = hms.split(':');
    let h = parts
        .next()
        .and_then(|p| p.parse::<u64>().ok())
        .ok_or_else(|| format!("Invalid hour in SRT timestamp '{raw}'"))?;
    let m = parts
        .next()
        .and_then(|p| p.parse::<u64>().ok())
        .filter(|&v| v < 60)
        .ok_or_else(|| format!("Invalid minute in SRT timestamp '{raw}'"))?;
    let s = parts
        .next()
        .and_then(|p| p.parse::<u64>().ok())
        .filter(|&v| v < 60)
        .ok_or_else(|| format!("Invalid second in SRT timestamp '{raw}'"))?;
    let ms = ms_str
        .parse::<u64>()
        .ok()
        .filter(|&v| v < 1000)
        .ok_or_else(|| format!("Invalid milliseconds in SRT timestamp '{raw}'"))?;
    if parts.next().is_some() {
        return Err(format!("Unexpected extra segment in SRT timestamp '{raw}'"));
    }
    let total_ms = h * 3_600_000 + m * 60_000 + s * 1_000 + ms;
    Ok(total_ms as f32 / 1000.0)
}
