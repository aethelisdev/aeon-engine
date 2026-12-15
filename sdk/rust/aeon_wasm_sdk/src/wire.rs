// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Keyed Inspector property metadata, hot-reload field snapshots, and override binary wire codecs
//! matching `crates/ae_scripting_wasm/src/abi_contract.rs` byte-for-byte.

use alloc::string::String;
use alloc::vec::Vec;

const VAL_TAG_BOOL: u8 = 0;
const VAL_TAG_INT: u8 = 1;
const VAL_TAG_FLOAT: u8 = 2;
const VAL_TAG_VEC3: u8 = 3;
const VAL_TAG_COLOR_RGBA: u8 = 4;
const VAL_TAG_ENTITY_GUID: u8 = 5;
const VAL_TAG_ASSET_PATH: u8 = 6;
const KIND_TAG_ENUM: u8 = 7;

/// Reflected property value serialized across the WASM host/guest boundary.
#[derive(Debug, Clone, PartialEq)]
pub enum PropertyValue {
    /// Boolean flag (`tag = 0`).
    Bool(bool),
    /// 64-bit signed integer (`tag = 1`).
    Int(i64),
    /// 32-bit float (`tag = 2`).
    Float(f32),
    /// 3D float vector (`tag = 3`).
    Vec3([f32; 3]),
    /// Linear RGBA color (`tag = 4`).
    ColorRgba([f32; 4]),
    /// 128-bit persistent `EntityGuid` in little-endian bytes (`tag = 5`).
    EntityGuid([u8; 16]),
    /// Workspace-relative asset path string (`tag = 6`).
    AssetPath(String),
    /// Zero-based enum variant index (`tag = 7`).
    Enum(u32),
}

/// Property schema kind tag for `ae_describe_properties`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PropertyKind<'a> {
    /// Boolean toggle.
    Bool,
    /// Integer slider/field.
    Int,
    /// Float slider/field.
    Float,
    /// 3D vector widget.
    Vec3,
    /// RGBA color picker.
    ColorRgba,
    /// Entity GUID reference picker.
    EntityGuid,
    /// Asset path slot.
    AssetPath,
    /// Named enum dropdown options.
    Enum(&'a [&'a str]),
}

/// Reflected Inspector property definition encoded by [`PropertySchemaEncoder`].
#[derive(Debug, Clone)]
pub struct PropertyDescriptor<'a> {
    /// Unique property field key matching snapshot/override keys.
    pub name: &'a str,
    /// Optional Inspector collapsible section group (`""` = ungrouped).
    pub group: &'a str,
    /// Editor control widget type.
    pub kind: PropertyKind<'a>,
    /// Default value applied before entity overrides.
    pub default_value: PropertyValue,
    /// Optional numeric `[min, max]` slider bounds.
    pub range: Option<[f32; 2]>,
    /// Optional scrub increment step.
    pub step: Option<f32>,
    /// Optional Inspector hover tooltip (`""` = none).
    pub tooltip: &'a str,
}

/// Encodes `[PropertyDescriptor]` schemas directly into the guest's `ae_describe_properties` buffer.
pub struct PropertySchemaEncoder {
    buf: Vec<u8>,
    count: u32,
}

impl Default for PropertySchemaEncoder {
    fn default() -> Self {
        Self::new()
    }
}

impl PropertySchemaEncoder {
    /// Creates a new property descriptor encoder initialized with a placeholder count header.
    #[must_use]
    pub fn new() -> Self {
        let mut buf = Vec::with_capacity(128);
        buf.extend_from_slice(&0_u32.to_le_bytes());
        Self { buf, count: 0 }
    }

    /// Appends one [`PropertyDescriptor`] to the wire schema payload.
    pub fn push(&mut self, desc: &PropertyDescriptor<'_>) {
        self.count = self.count.saturating_add(1);
        push_str(&mut self.buf, desc.name);
        push_str(&mut self.buf, desc.group);
        match desc.kind {
            PropertyKind::Bool => self.buf.push(VAL_TAG_BOOL),
            PropertyKind::Int => self.buf.push(VAL_TAG_INT),
            PropertyKind::Float => self.buf.push(VAL_TAG_FLOAT),
            PropertyKind::Vec3 => self.buf.push(VAL_TAG_VEC3),
            PropertyKind::ColorRgba => self.buf.push(VAL_TAG_COLOR_RGBA),
            PropertyKind::EntityGuid => self.buf.push(VAL_TAG_ENTITY_GUID),
            PropertyKind::AssetPath => self.buf.push(VAL_TAG_ASSET_PATH),
            PropertyKind::Enum(variants) => {
                self.buf.push(KIND_TAG_ENUM);
                let vc = u16::try_from(variants.len().min(256)).unwrap_or(256);
                self.buf.extend_from_slice(&vc.to_le_bytes());
                for v in variants.iter().take(vc as usize) {
                    push_str(&mut self.buf, v);
                }
            }
        }
        push_property_value(&mut self.buf, &desc.default_value);
        if let Some([min_v, max_v]) = desc.range {
            self.buf.push(1);
            self.buf.extend_from_slice(&min_v.to_le_bytes());
            self.buf.extend_from_slice(&max_v.to_le_bytes());
        } else {
            self.buf.push(0);
        }
        if let Some(step) = desc.step {
            self.buf.push(1);
            self.buf.extend_from_slice(&step.to_le_bytes());
        } else {
            self.buf.push(0);
        }
        push_str(&mut self.buf, desc.tooltip);
    }

    /// Copies the finalized schema wire bytes into `out_ptr..out_ptr + out_cap` if it fits.
    ///
    /// Returns written byte count (`0` on capacity overflow).
    pub fn write_into_guest(mut self, out_ptr: i32, out_cap: i32) -> i32 {
        let count_bytes = self.count.to_le_bytes();
        self.buf[..4].copy_from_slice(&count_bytes);
        write_guest_slice(&self.buf, out_ptr, out_cap)
    }

    /// Finalizes and returns raw encoded descriptor bytes (useful in unit tests or custom buffers).
    #[must_use]
    pub fn finish_bytes(mut self) -> Vec<u8> {
        self.buf[..4].copy_from_slice(&self.count.to_le_bytes());
        self.buf
    }
}

/// Keyed mutable field serializer backing hot-reload state preservation (`ae_serialize_fields`).
pub struct StateSnapshotWriter {
    buf: Vec<u8>,
    count: u32,
}

impl Default for StateSnapshotWriter {
    fn default() -> Self {
        Self::new()
    }
}

impl StateSnapshotWriter {
    /// Creates an empty keyed snapshot writer.
    #[must_use]
    pub fn new() -> Self {
        let mut buf = Vec::with_capacity(64);
        buf.extend_from_slice(&0_u32.to_le_bytes());
        Self { buf, count: 0 }
    }

    /// Appends one keyed mutable field (`key`, `value`) into the snapshot stream.
    pub fn write_field(&mut self, key: &str, value: &PropertyValue) {
        self.count = self.count.saturating_add(1);
        push_str(&mut self.buf, key);
        push_property_value(&mut self.buf, value);
    }

    /// Copies finalized snapshot bytes into guest output slice `out_ptr..out_ptr + out_cap`.
    pub fn write_into_guest(mut self, out_ptr: i32, out_cap: i32) -> i32 {
        self.buf[..4].copy_from_slice(&self.count.to_le_bytes());
        write_guest_slice(&self.buf, out_ptr, out_cap)
    }

    /// Finalizes and returns raw snapshot bytes.
    #[must_use]
    pub fn finish_bytes(mut self) -> Vec<u8> {
        self.buf[..4].copy_from_slice(&self.count.to_le_bytes());
        self.buf
    }
}

/// Iterates over `(key, PropertyValue)` entries inside `ae_deserialize_fields` wire payloads.
pub struct StateSnapshotReader<'a> {
    cursor: WireCursor<'a>,
    remaining: usize,
}

impl<'a> StateSnapshotReader<'a> {
    /// Parses snapshot header from raw `bytes`.
    #[must_use]
    pub fn from_bytes(bytes: &'a [u8]) -> Option<Self> {
        let mut cursor = WireCursor::new(bytes);
        let count = cursor.read_u32()? as usize;
        Some(Self {
            cursor,
            remaining: count.min(4_096),
        })
    }

    /// Borrows the snapshot buffer passed by the host into `ae_deserialize_fields`.
    #[must_use]
    pub fn from_guest_ptr(in_ptr: i32, in_len: i32) -> Option<Self> {
        let slice = read_guest_slice(in_ptr, in_len)?;
        Self::from_bytes(slice)
    }
}

impl<'a> Iterator for StateSnapshotReader<'a> {
    type Item = (&'a str, PropertyValue);

    fn next(&mut self) -> Option<Self::Item> {
        if self.remaining == 0 {
            return None;
        }
        self.remaining -= 1;
        let name = self.cursor.read_str()?;
        let val = read_property_value(&mut self.cursor)?;
        Some((name, val))
    }
}

/// Decodes a single Inspector property assignment (`ae_apply_property` payload) into `(key, value)`.
#[must_use]
pub fn decode_property_assignment(bytes: &[u8]) -> Option<(&str, PropertyValue)> {
    let mut cursor = WireCursor::new(bytes);
    let key = cursor.read_str()?;
    let val = read_property_value(&mut cursor)?;
    Some((key, val))
}

/// Decodes a host-provided property assignment slice (`in_ptr..in_ptr + in_len`) for `ae_apply_property`.
#[must_use]
pub fn decode_property_assignment_ptr<'a>(
    in_ptr: i32,
    in_len: i32,
) -> Option<(&'a str, PropertyValue)> {
    let slice = read_guest_slice(in_ptr, in_len)?;
    decode_property_assignment(slice)
}

/// Encodes one live property value into `out_ptr..out_ptr + out_cap` for `ae_read_property`.
pub fn write_property_value_into_guest(value: &PropertyValue, out_ptr: i32, out_cap: i32) -> i32 {
    let mut buf = Vec::with_capacity(24);
    push_property_value(&mut buf, value);
    write_guest_slice(&buf, out_ptr, out_cap)
}

/// Safely borrows a host-provided UTF-8 slice from guest linear memory (e.g. `ae_on_custom_call`
/// or `ae_read_property` name pointers), returning `None` when pointers are non-positive or invalid UTF-8.
#[must_use]
pub fn read_guest_str<'a>(ptr: i32, len: i32) -> Option<&'a str> {
    let slice = read_guest_slice(ptr, len)?;
    core::str::from_utf8(slice).ok()
}

fn read_guest_slice<'a>(ptr: i32, len: i32) -> Option<&'a [u8]> {
    let count = usize::try_from(len).ok()?;
    if ptr <= 0 {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts(ptr as usize as *const u8, count) })
}

fn write_guest_slice(data: &[u8], out_ptr: i32, out_cap: i32) -> i32 {
    let Ok(cap) = usize::try_from(out_cap) else {
        return 0;
    };
    if out_ptr <= 0 || data.len() > cap {
        return 0;
    }
    let dst = unsafe { core::slice::from_raw_parts_mut(out_ptr as usize as *mut u8, data.len()) };
    dst.copy_from_slice(data);
    i32::try_from(data.len()).unwrap_or(0)
}

fn push_str(buf: &mut Vec<u8>, s: &str) {
    let len = u16::try_from(s.len()).unwrap_or(u16::MAX);
    buf.extend_from_slice(&len.to_le_bytes());
    buf.extend_from_slice(&s.as_bytes()[..len as usize]);
}

fn push_property_value(buf: &mut Vec<u8>, value: &PropertyValue) {
    match value {
        PropertyValue::Bool(v) => {
            buf.push(VAL_TAG_BOOL);
            buf.push(u8::from(*v));
        }
        PropertyValue::Int(v) => {
            buf.push(VAL_TAG_INT);
            buf.extend_from_slice(&v.to_le_bytes());
        }
        PropertyValue::Float(v) => {
            buf.push(VAL_TAG_FLOAT);
            buf.extend_from_slice(&v.to_le_bytes());
        }
        PropertyValue::Vec3(v) => {
            buf.push(VAL_TAG_VEC3);
            for c in v {
                buf.extend_from_slice(&c.to_le_bytes());
            }
        }
        PropertyValue::ColorRgba(v) => {
            buf.push(VAL_TAG_COLOR_RGBA);
            for c in v {
                buf.extend_from_slice(&c.to_le_bytes());
            }
        }
        PropertyValue::EntityGuid(guid) => {
            buf.push(VAL_TAG_ENTITY_GUID);
            buf.extend_from_slice(guid);
        }
        PropertyValue::AssetPath(path) => {
            buf.push(VAL_TAG_ASSET_PATH);
            push_str(buf, path);
        }
        PropertyValue::Enum(selected) => {
            buf.push(KIND_TAG_ENUM);
            buf.extend_from_slice(&selected.to_le_bytes());
        }
    }
}

fn read_property_value(cursor: &mut WireCursor<'_>) -> Option<PropertyValue> {
    let tag = cursor.read_u8()?;
    match tag {
        VAL_TAG_BOOL => Some(PropertyValue::Bool(cursor.read_u8()? != 0)),
        VAL_TAG_INT => Some(PropertyValue::Int(cursor.read_i64()?)),
        VAL_TAG_FLOAT => Some(PropertyValue::Float(cursor.read_f32()?)),
        VAL_TAG_VEC3 => Some(PropertyValue::Vec3([
            cursor.read_f32()?,
            cursor.read_f32()?,
            cursor.read_f32()?,
        ])),
        VAL_TAG_COLOR_RGBA => Some(PropertyValue::ColorRgba([
            cursor.read_f32()?,
            cursor.read_f32()?,
            cursor.read_f32()?,
            cursor.read_f32()?,
        ])),
        VAL_TAG_ENTITY_GUID => Some(PropertyValue::EntityGuid(cursor.read_bytes16()?)),
        VAL_TAG_ASSET_PATH => Some(PropertyValue::AssetPath(String::from(cursor.read_str()?))),
        KIND_TAG_ENUM => Some(PropertyValue::Enum(cursor.read_u32()?)),
        _ => None,
    }
}

struct WireCursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> WireCursor<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let end = self.offset.checked_add(len)?;
        let slice = self.bytes.get(self.offset..end)?;
        self.offset = end;
        Some(slice)
    }

    fn read_u8(&mut self) -> Option<u8> {
        self.take(1).map(|s| s[0])
    }

    fn read_u16(&mut self) -> Option<u16> {
        let raw: [u8; 2] = self.take(2)?.try_into().ok()?;
        Some(u16::from_le_bytes(raw))
    }

    fn read_u32(&mut self) -> Option<u32> {
        let raw: [u8; 4] = self.take(4)?.try_into().ok()?;
        Some(u32::from_le_bytes(raw))
    }

    fn read_bytes16(&mut self) -> Option<[u8; 16]> {
        self.take(16)?.try_into().ok()
    }

    fn read_i64(&mut self) -> Option<i64> {
        let raw: [u8; 8] = self.take(8)?.try_into().ok()?;
        Some(i64::from_le_bytes(raw))
    }

    fn read_f32(&mut self) -> Option<f32> {
        let raw: [u8; 4] = self.take(4)?.try_into().ok()?;
        Some(f32::from_le_bytes(raw))
    }

    fn read_str(&mut self) -> Option<&'a str> {
        let len = self.read_u16()? as usize;
        let raw = self.take(len)?;
        core::str::from_utf8(raw).ok()
    }
}
