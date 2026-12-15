// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Safe zero-`unsafe` WebAssembly binary `"name"` custom section parser for readable
//! trap diagnostics and function-name resolution.

use std::collections::BTreeMap;

const WASM_MAGIC_AND_VERSION: [u8; 8] = [0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00];
const CUSTOM_SECTION_ID: u8 = 0;
const NAME_SUBSECTION_MODULE: u8 = 0;
const NAME_SUBSECTION_FUNCTION: u8 = 1;
const MAX_PARSED_FUNCTION_NAMES: usize = 65_536;

/// Extracted WebAssembly debug names from a module's binary `"name"` custom section.
///
/// Used cleanly on runtime traps and out-of-fuel diagnostics to surface meaningful function and
/// module identifiers instead of opaque bytecode offsets.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WasmDebugNames {
    /// Optional human-readable module name recorded in subsection `0`.
    pub module_name: Option<String>,
    /// Mapping from WebAssembly function index to debug symbol name (`subsection 1`).
    pub function_names: BTreeMap<u32, String>,
}

impl WasmDebugNames {
    /// Parses the WebAssembly `"name"` custom section from raw `.wasm` binary bytes.
    ///
    /// Non-binary inputs (such as plain `.wat` text) or truncated/malformed custom sections
    /// degrade gracefully to empty debug metadata without panicking.
    #[must_use]
    pub fn parse(bytes: &[u8]) -> Self {
        let mut out = Self::default();
        if !bytes.starts_with(&WASM_MAGIC_AND_VERSION) {
            return out;
        }
        let mut cursor = ByteCursor::new(&bytes[WASM_MAGIC_AND_VERSION.len()..]);
        while !cursor.is_empty() {
            let Some(section_id) = cursor.read_u8() else {
                break;
            };
            let Some(section_len) = cursor.read_leb_u32() else {
                break;
            };
            let Some(payload) = cursor.read_slice(section_len as usize) else {
                break;
            };
            if section_id == CUSTOM_SECTION_ID {
                parse_custom_section(payload, &mut out);
            }
        }
        out
    }

    /// Resolves a WebAssembly function index into its debug name, if present.
    #[must_use]
    pub fn function_name(&self, func_idx: u32) -> Option<&str> {
        self.function_names.get(&func_idx).map(String::as_str)
    }

    /// Formats known trace frames or entry fallback into readable function labels.
    #[must_use]
    pub fn resolve_trace_or_fallback(&self, entry_export: &str, raw_error: &str) -> Vec<String> {
        let mut frames = Vec::new();
        for token in raw_error.split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_') {
            if let Some(rest) = token.strip_prefix("func")
                && let Ok(idx) = rest.parse::<u32>()
                && let Some(name) = self.function_names.get(&idx)
            {
                frames.push(format!("{name} (#{idx})"));
            }
        }
        if frames.is_empty() {
            if let Some(module) = &self.module_name {
                frames.push(format!("{module}::{entry_export}"));
            } else {
                frames.push(entry_export.to_string());
            }
        }
        frames
    }
}

fn parse_custom_section(payload: &[u8], out: &mut WasmDebugNames) {
    let mut cursor = ByteCursor::new(payload);
    let Some(name_len) = cursor.read_leb_u32() else {
        return;
    };
    let Some(name_bytes) = cursor.read_slice(name_len as usize) else {
        return;
    };
    if name_bytes != b"name" {
        return;
    }

    while !cursor.is_empty() {
        let Some(sub_id) = cursor.read_u8() else {
            break;
        };
        let Some(sub_len) = cursor.read_leb_u32() else {
            break;
        };
        let Some(sub_payload) = cursor.read_slice(sub_len as usize) else {
            break;
        };
        match sub_id {
            NAME_SUBSECTION_MODULE => {
                let mut sub = ByteCursor::new(sub_payload);
                if let Some(len) = sub.read_leb_u32()
                    && let Some(raw) = sub.read_slice(len as usize)
                    && let Ok(text) = std::str::from_utf8(raw)
                {
                    out.module_name = Some(text.to_string());
                }
            }
            NAME_SUBSECTION_FUNCTION => parse_function_name_map(sub_payload, out),
            _ => {}
        }
    }
}

fn parse_function_name_map(payload: &[u8], out: &mut WasmDebugNames) {
    let mut cursor = ByteCursor::new(payload);
    let Some(count) = cursor.read_leb_u32() else {
        return;
    };
    let capped = (count as usize).min(MAX_PARSED_FUNCTION_NAMES);
    for _ in 0..capped {
        let Some(func_idx) = cursor.read_leb_u32() else {
            break;
        };
        let Some(len) = cursor.read_leb_u32() else {
            break;
        };
        let Some(name_bytes) = cursor.read_slice(len as usize) else {
            break;
        };
        if let Ok(name) = std::str::from_utf8(name_bytes)
            && !name.is_empty()
        {
            out.function_names.insert(func_idx, name.to_string());
        }
    }
}

struct ByteCursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> ByteCursor<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    const fn is_empty(&self) -> bool {
        self.offset >= self.bytes.len()
    }

    fn read_u8(&mut self) -> Option<u8> {
        let b = *self.bytes.get(self.offset)?;
        self.offset += 1;
        Some(b)
    }

    fn read_slice(&mut self, len: usize) -> Option<&'a [u8]> {
        let end = self.offset.checked_add(len)?;
        let slice = self.bytes.get(self.offset..end)?;
        self.offset = end;
        Some(slice)
    }

    fn read_leb_u32(&mut self) -> Option<u32> {
        let mut result: u32 = 0;
        let mut shift: u32 = 0;
        for _ in 0..5 {
            let byte = self.read_u8()?;
            result |= u32::from(byte & 0x7F).checked_shl(shift)?;
            if (byte & 0x80) == 0 {
                return Some(result);
            }
            shift += 7;
        }
        None
    }
}
