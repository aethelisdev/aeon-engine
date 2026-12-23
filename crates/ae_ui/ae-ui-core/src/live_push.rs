// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Checksummed `AETP` wire protocol shared across desktop editor Live Push senders
//! (`ae_editor_app` / `ae_uidesign`) and standalone runtime receivers (`ae_runtime`).
//!
//! Frame layout (`16`-byte little-endian header + UTF-8 JSON body):
//! - bytes `0..4`: ASCII magic `b"AETP"`
//! - bytes `4..8`: wire version `u32` ([`LIVE_PUSH_VERSION`])
//! - bytes `8..12`: JSON payload byte length `u32` (capped at [`MAX_LIVE_PUSH_PAYLOAD_BYTES`])
//! - bytes `12..16`: FNV-1a 32-bit checksum of the JSON payload bytes

use serde::{Deserialize, Serialize};
use std::io::{Read, Write};

/// Magic prefix identifying framed Live Device Push packets (`AETP`).
pub const LIVE_PUSH_MAGIC: [u8; 4] = *b"AETP";

/// Current wire version for [`encode_live_push_frame`] and [`decode_live_push_frame`].
pub const LIVE_PUSH_VERSION: u32 = 1;

/// Default TCP port used by desktop editor Live Device Push senders and runtime receivers.
pub const DEFAULT_LIVE_PUSH_PORT: u16 = 47820;

/// Fixed byte length of the `AETP` frame header preceding the UTF-8 JSON body.
pub const LIVE_PUSH_HEADER_BYTES: usize = 16;

/// Defensive maximum JSON payload size (`16 MiB`) preventing oversized allocations on corrupt input.
pub const MAX_LIVE_PUSH_PAYLOAD_BYTES: usize = 16 * 1024 * 1024;

/// Framed Live Device Push packet sent over USB or TCP/LAN transports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiLivePushPayload {
    /// Monotonic hot-reload revision number.
    pub revision: u64,
    /// Target virtual UI asset path (e.g. `"Content/ui/hud.aeuitree"`).
    pub virtual_path: String,
    /// UTF-8 JSON/text asset payload body.
    pub body_json: String,
}

/// Encodes `payload` into a checksummed `AETP` binary wire frame (`16B` header + UTF-8 JSON).
pub fn encode_live_push_frame(payload: &UiLivePushPayload) -> Result<Vec<u8>, String> {
    let json = serde_json::to_vec(payload).map_err(|e| e.to_string())?;
    if json.len() > MAX_LIVE_PUSH_PAYLOAD_BYTES {
        return Err(format!(
            "Live push payload exceeds {} byte limit",
            MAX_LIVE_PUSH_PAYLOAD_BYTES
        ));
    }
    let len = u32::try_from(json.len()).map_err(|_| "Live push payload exceeds u32 max")?;
    let hash = fnv1a_32(&json);
    let mut out = Vec::with_capacity(LIVE_PUSH_HEADER_BYTES + json.len());
    out.extend_from_slice(&LIVE_PUSH_MAGIC);
    out.extend_from_slice(&LIVE_PUSH_VERSION.to_le_bytes());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&hash.to_le_bytes());
    out.extend_from_slice(&json);
    Ok(out)
}

/// Validates and decodes a complete `AETP` binary wire frame back into [`UiLivePushPayload`].
pub fn decode_live_push_frame(bytes: &[u8]) -> Result<UiLivePushPayload, String> {
    let (len, expected_hash) = parse_header(bytes)?;
    let body = bytes
        .get(LIVE_PUSH_HEADER_BYTES..LIVE_PUSH_HEADER_BYTES + len)
        .ok_or_else(|| "Truncated live push frame payload".to_string())?;
    if bytes.len() != LIVE_PUSH_HEADER_BYTES + len {
        return Err("Trailing bytes in live push frame".to_string());
    }
    decode_verified_body(body, expected_hash)
}

/// Writes an already-encoded `AETP` frame completely to `writer` and flushes it.
pub fn write_live_push_frame_to<W: Write>(writer: &mut W, frame: &[u8]) -> Result<(), String> {
    let _ = parse_header(frame)?;
    writer.write_all(frame).map_err(|e| e.to_string())?;
    writer.flush().map_err(|e| e.to_string())
}

/// Reads exactly one `AETP` frame from `reader`, validating header magic, version, length cap,
/// and FNV-1a checksum.
pub fn read_live_push_frame_from<R: Read>(reader: &mut R) -> Result<UiLivePushPayload, String> {
    let mut header = [0u8; LIVE_PUSH_HEADER_BYTES];
    reader.read_exact(&mut header).map_err(|e| e.to_string())?;
    let (len, expected_hash) = parse_header(&header)?;
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body).map_err(|e| e.to_string())?;
    decode_verified_body(&body, expected_hash)
}

fn parse_header(bytes: &[u8]) -> Result<(usize, u32), String> {
    if bytes.len() < LIVE_PUSH_HEADER_BYTES {
        return Err("Live push frame shorter than 16-byte header".to_string());
    }
    if bytes[0..4] != LIVE_PUSH_MAGIC {
        return Err("Invalid live push frame magic".to_string());
    }
    let version = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    if version != LIVE_PUSH_VERSION {
        return Err(format!("Unsupported live push frame version {version}"));
    }
    let len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    if len > MAX_LIVE_PUSH_PAYLOAD_BYTES {
        return Err(format!(
            "Live push payload length {len} exceeds {} byte limit",
            MAX_LIVE_PUSH_PAYLOAD_BYTES
        ));
    }
    let expected_hash = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
    Ok((len, expected_hash))
}

fn decode_verified_body(body: &[u8], expected_hash: u32) -> Result<UiLivePushPayload, String> {
    if fnv1a_32(body) != expected_hash {
        return Err("Live push frame checksum mismatch".to_string());
    }
    serde_json::from_slice(body).map_err(|e| e.to_string())
}

fn fnv1a_32(bytes: &[u8]) -> u32 {
    let mut hash = 0x811c_9dc5u32;
    for &b in bytes {
        hash ^= b as u32;
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn test_aetp_wire_round_trip_and_fault_rejection() {
        let payload = UiLivePushPayload {
            revision: 7,
            virtual_path: "Content/ui/hud.aeuitree".to_string(),
            body_json: "{\"nodes\":[]}".to_string(),
        };
        let frame = encode_live_push_frame(&payload).expect("encode");
        assert_eq!(decode_live_push_frame(&frame).expect("decode"), payload);

        let mut cursor = Cursor::new(&frame);
        assert_eq!(
            read_live_push_frame_from(&mut cursor).expect("stream decode"),
            payload
        );

        let mut bad_magic = frame.clone();
        bad_magic[0] = b'X';
        assert!(decode_live_push_frame(&bad_magic).is_err());

        let mut bad_checksum = frame.clone();
        let last = bad_checksum.len() - 1;
        bad_checksum[last] ^= 0xFF;
        assert!(decode_live_push_frame(&bad_checksum).is_err());

        let mut oversized = frame;
        oversized[8..12].copy_from_slice(&((MAX_LIVE_PUSH_PAYLOAD_BYTES as u32) + 1).to_le_bytes());
        assert!(decode_live_push_frame(&oversized).is_err());
    }
}
