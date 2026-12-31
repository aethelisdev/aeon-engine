// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Canonical C-ABI constants, guest linear memory bounds-checked serialization, key/mouse
//! ABI decoding, and compact binary property/snapshot wire codecs.
//!
//! Shared cleanly by both Wasmi (`Faz 2A`) and optional Wasmtime (`Faz 2B`) host linkers.

use ae_input::{KeyCode, MouseButton};
use ae_plugin_api::{EntityGuid, ScriptPropertyValue};
use ae_scripting::{
    ScriptLifecyclePhase, ScriptPropertyDescriptor, ScriptPropertyKind, ScriptStateSnapshot,
    SymbolInterner,
};
use bytemuck::{Pod, bytes_of, try_from_bytes};

/// WebAssembly import module namespace hosting all Aeon Engine functions.
pub const AEON_IMPORT_MODULE: &str = "aeon";
/// Default linear memory export name expected on guest modules.
pub const EXPORT_MEMORY: &str = "memory";
/// Optional exported callback returning guest byte offset for [`crate::FrameContextSlab`].
pub const EXPORT_FRAME_CONTEXT_PTR: &str = "ae_frame_context_ptr";

/// Lifecycle export: edit-time validation (`ae_on_validate(entity: u64)`).
pub const EXPORT_ON_VALIDATE: &str = "ae_on_validate";
/// Lifecycle export: start hook (`ae_on_start(entity: u64)`).
pub const EXPORT_ON_START: &str = "ae_on_start";
/// Lifecycle export: fixed physics step (`ae_on_fixed_update(entity: u64, fixed_dt: f32)`).
pub const EXPORT_ON_FIXED_UPDATE: &str = "ae_on_fixed_update";
/// Lifecycle export: variable frame update (`ae_on_update(entity: u64, dt: f32)`).
pub const EXPORT_ON_UPDATE: &str = "ae_on_update";
/// Lifecycle export: late update (`ae_on_late_update(entity: u64, dt: f32)`).
pub const EXPORT_ON_LATE_UPDATE: &str = "ae_on_late_update";
/// Lifecycle export: destroy cleanup (`ae_on_destroy(entity: u64)`).
pub const EXPORT_ON_DESTROY: &str = "ae_on_destroy";

/// Physics export: collision enter (`(entity: u64, other: u64, nx: f32, ny: f32, nz: f32, impulse: f32)`).
pub const EXPORT_ON_COLLISION_ENTER: &str = "ae_on_collision_enter";
/// Physics export: collision stay (`(entity: u64, other: u64, nx: f32, ny: f32, nz: f32, impulse: f32)`).
pub const EXPORT_ON_COLLISION_STAY: &str = "ae_on_collision_stay";
/// Physics export: collision exit (`(entity: u64, other: u64)`).
pub const EXPORT_ON_COLLISION_EXIT: &str = "ae_on_collision_exit";
/// Physics export: sensor trigger enter (`(entity: u64, other: u64)`).
pub const EXPORT_ON_TRIGGER_ENTER: &str = "ae_on_trigger_enter";
/// Physics export: sensor trigger stay (`(entity: u64, other: u64)`).
pub const EXPORT_ON_TRIGGER_STAY: &str = "ae_on_trigger_stay";
/// Physics export: sensor trigger exit (`(entity: u64, other: u64)`).
pub const EXPORT_ON_TRIGGER_EXIT: &str = "ae_on_trigger_exit";
/// Physics export: 2D joint break notification (`(entity: u64, connected: u64, dynamic_joint_id: u64, peak_force: f32, peak_torque: f32)`).
pub const EXPORT_ON_JOINT_BROKEN_2D: &str = "ae_on_joint_broken_2d";

/// Messaging export: signal delivery (`(entity: u64, sender: u64, sig_sym: u32, p0..p3: f32)`).
pub const EXPORT_ON_SIGNAL: &str = "ae_on_signal";
/// Scheduler export: timer fire (`(entity: u64, timer_sym: u32)`).
pub const EXPORT_ON_TIMER: &str = "ae_on_timer";
/// Cross-script export: custom function dispatch (`(entity: u64, fn_ptr: i32, fn_len: i32, payload_ptr: i32, payload_len: i32) -> i32`).
pub const EXPORT_ON_CUSTOM_CALL: &str = "ae_on_custom_call";
/// Animation export: point event (`(entity: u64, event_id: u32, name_ptr: i32, name_len: i32, float_val: f32, int_val: i32)`).
pub const EXPORT_ON_ANIMATION_EVENT: &str = "ae_on_animation_event";
/// Animation export: windowed event phase (`(entity: u64, event_id: u32, phase: u32, name_ptr: i32, name_len: i32, float_val: f32, int_val: i32)`).
pub const EXPORT_ON_ANIMATION_EVENT_WINDOW: &str = "ae_on_animation_event_window";
/// Animation export: state machine enter (`(entity: u64, layer_id: u32, state_id: u32, name_ptr: i32, name_len: i32)`).
pub const EXPORT_ON_STATE_ENTER: &str = "ae_on_state_enter";
/// Animation export: state machine exit (`(entity: u64, layer_id: u32, state_id: u32, name_ptr: i32, name_len: i32)`).
pub const EXPORT_ON_STATE_EXIT: &str = "ae_on_state_exit";

/// UI export: button/interactive activation (`(entity: u64, target: u64)`).
pub const EXPORT_ON_UI_CLICK: &str = "ae_on_ui_click";
/// UI export: pointer/touch down on interactive node (`(entity: u64, target: u64, button: u32)`).
pub const EXPORT_ON_UI_POINTER_DOWN: &str = "ae_on_ui_pointer_down";
/// UI export: pointer/touch release from pressed node (`(entity: u64, target: u64, button: u32)`).
pub const EXPORT_ON_UI_POINTER_UP: &str = "ae_on_ui_pointer_up";
/// UI export: reflected value change (`(entity: u64, target: u64, prop_ptr: i32, prop_len: i32, val_ptr: i32, val_len: i32, float_val: f32)`).
pub const EXPORT_ON_UI_VALUE_CHANGED: &str = "ae_on_ui_value_changed";
/// UI export: text input submit (`(entity: u64, target: u64, ptr: i32, len: i32)`).
pub const EXPORT_ON_UI_SUBMIT: &str = "ae_on_ui_submit";
/// UI export: focus enter/exit (`(entity: u64, target: u64, focused: i32, player: u32)`).
pub const EXPORT_ON_UI_FOCUS: &str = "ae_on_ui_focus";
/// UI export: ScreenFlow route enter/exit (`(entity: u64, route_ptr: i32, route_len: i32, entered: i32)`).
pub const EXPORT_ON_UI_SCREEN_TRANSITION: &str = "ae_on_ui_screen_transition";
/// UI export: drag-drop lifecycle (`(entity: u64, src: u64, dst: u64, kind: u32, key_ptr: i32, key_len: i32)`).
pub const EXPORT_ON_UI_DRAG: &str = "ae_on_ui_drag";
/// UI export: named UI action trigger (`(entity: u64, target: u64, ptr: i32, len: i32)`).
pub const EXPORT_ON_UI_ACTION: &str = "ae_on_ui_action";
/// UI export: VirtualList slot bind (`(entity: u64, list: u64, item: u64, index: u32, key_ptr: i32, key_len: i32)`).
pub const EXPORT_ON_UI_LIST_BIND: &str = "ae_on_ui_list_bind";

/// Scene export: awake hook invoked after Gate 2 cache sync (`(entity: u64)`).
pub const EXPORT_ON_AWAKE: &str = "ae_on_awake";
/// Scene export: fired before despawning a scene (`(entity: u64, handle: i64, name_ptr: i32, name_len: i32)`).
pub const EXPORT_ON_SCENE_UNLOADING: &str = "ae_on_scene_unloading";
/// Scene export: fired after teardown and selective pruning (`(entity: u64, handle: i64, name_ptr: i32, name_len: i32)`).
pub const EXPORT_ON_SCENE_UNLOADED: &str = "ae_on_scene_unloaded";
/// Scene export: fired after Awake prior to Start (`(entity: u64, handle: i64, name_ptr: i32, name_len: i32, mode: u32)`).
pub const EXPORT_ON_SCENE_LOADED: &str = "ae_on_scene_loaded";
/// Scene export: fired when authoritative active scene changes (`(entity: u64, prev: i64, next: i64)`).
pub const EXPORT_ON_ACTIVE_SCENE_CHANGED: &str = "ae_on_active_scene_changed";
/// Scene export: fired when a scene operation fails safely (`(entity: u64, op_id: i64, target_ptr: i32, target_len: i32, error_code: u32)`).
pub const EXPORT_ON_SCENE_LOAD_FAILED: &str = "ae_on_scene_load_failed";

/// Reflection export: writes encoded property descriptors (`(out_ptr: i32, out_cap: i32) -> i32`).
pub const EXPORT_DESCRIBE_PROPERTIES: &str = "ae_describe_properties";
/// Snapshot export: writes encoded mutable fields (`(out_ptr: i32, out_cap: i32) -> i32`).
pub const EXPORT_SERIALIZE_FIELDS: &str = "ae_serialize_fields";
/// Snapshot export: restores encoded mutable fields (`(in_ptr: i32, in_len: i32)`).
pub const EXPORT_DESERIALIZE_FIELDS: &str = "ae_deserialize_fields";
/// Property override export (`(in_ptr: i32, in_len: i32) -> i32`).
pub const EXPORT_APPLY_PROPERTY: &str = "ae_apply_property";
/// Live property reader export (`(name_ptr: i32, name_len: i32, out_ptr: i32, out_cap: i32) -> i32`).
pub const EXPORT_READ_PROPERTY: &str = "ae_read_property";
/// Scratch buffer export for host->guest payloads (`ae_host_scratch_ptr() -> i32`, optional; falls back to stack/fixed scratch offset).
pub const EXPORT_HOST_SCRATCH_PTR: &str = "ae_host_scratch_ptr";

/// Fallback guest memory byte offset for short host->guest transfers when `ae_host_scratch_ptr` is not exported.
pub const DEFAULT_SCRATCH_OFFSET: u32 = 1024;
/// Scratch transfer buffer capacity in bytes (`16 KiB`).
pub const HOST_SCRATCH_CAPACITY: usize = 16 * 1024;

const VAL_TAG_BOOL: u8 = 0;
const VAL_TAG_INT: u8 = 1;
const VAL_TAG_FLOAT: u8 = 2;
const VAL_TAG_VEC3: u8 = 3;
const VAL_TAG_COLOR_RGBA: u8 = 4;
const VAL_TAG_ENTITY_GUID: u8 = 5;
const VAL_TAG_ASSET_PATH: u8 = 6;
const KIND_TAG_ENUM: u8 = 7;

/// Maps a [`ScriptLifecyclePhase`] to its canonical C ABI export function name.
#[must_use]
pub const fn lifecycle_export_name(phase: ScriptLifecyclePhase) -> &'static str {
    match phase {
        ScriptLifecyclePhase::Validate => EXPORT_ON_VALIDATE,
        ScriptLifecyclePhase::Start => EXPORT_ON_START,
        ScriptLifecyclePhase::FixedUpdate => EXPORT_ON_FIXED_UPDATE,
        ScriptLifecyclePhase::Update => EXPORT_ON_UPDATE,
        ScriptLifecyclePhase::LateUpdate => EXPORT_ON_LATE_UPDATE,
        ScriptLifecyclePhase::Destroy => EXPORT_ON_DESTROY,
    }
}

/// Validates and borrows a guest byte slice cleanly without overflowing linear memory.
pub fn read_guest_bytes(
    mem: &[u8],
    ptr: i32,
    len: i32,
    max_len: usize,
) -> Result<&[u8], &'static str> {
    let start = usize::try_from(ptr).map_err(|_| "negative guest pointer")?;
    let count = usize::try_from(len).map_err(|_| "negative guest length")?;
    if count > max_len {
        return Err("guest slice exceeds sandbox limit");
    }
    let end = start.checked_add(count).ok_or("guest slice overflow")?;
    mem.get(start..end).ok_or("guest read out of bounds")
}

/// Validates and decodes a UTF-8 string slice from guest linear memory.
pub fn read_guest_utf8(
    mem: &[u8],
    ptr: i32,
    len: i32,
    max_len: usize,
) -> Result<&str, &'static str> {
    let bytes = read_guest_bytes(mem, ptr, len, max_len)?;
    std::str::from_utf8(bytes).map_err(|_| "guest string is invalid UTF-8")
}

/// Validates and writes raw bytes into guest linear memory.
pub fn write_guest_bytes(mem: &mut [u8], ptr: i32, data: &[u8]) -> Result<(), &'static str> {
    let start = usize::try_from(ptr).map_err(|_| "negative guest pointer")?;
    let end = start
        .checked_add(data.len())
        .ok_or("guest write overflow")?;
    let dst = mem.get_mut(start..end).ok_or("guest write out of bounds")?;
    dst.copy_from_slice(data);
    Ok(())
}

/// Reads a single `Pod` value from guest linear memory (unaligned-safe via byte copy).
pub fn read_guest_pod<T: Pod + Default>(mem: &[u8], ptr: i32) -> Result<T, &'static str> {
    let size = core::mem::size_of::<T>();
    let raw = read_guest_bytes(mem, ptr, size as i32, size)?;
    if let Ok(aligned) = try_from_bytes::<T>(raw) {
        return Ok(*aligned);
    }
    let mut value = T::default();
    let dst = bytemuck::bytes_of_mut(&mut value);
    dst.copy_from_slice(raw);
    Ok(value)
}

/// Writes a single `Pod` value cleanly into guest linear memory.
pub fn write_guest_pod<T: Pod>(mem: &mut [u8], ptr: i32, value: &T) -> Result<(), &'static str> {
    write_guest_bytes(mem, ptr, bytes_of(value))
}

/// Reads an array of `Pod` elements (`count <= max_items`) from guest linear memory into `out`,
/// reusing existing heap capacity so steady-state batches perform zero allocations.
pub fn read_guest_pod_into<T: Pod + Default>(
    mem: &[u8],
    ptr: i32,
    count: i32,
    max_items: usize,
    out: &mut Vec<T>,
) -> Result<(), &'static str> {
    out.clear();
    let count_usize = usize::try_from(count).map_err(|_| "negative batch count")?;
    if count_usize > max_items {
        return Err("batch item count exceeds sandbox limit");
    }
    let elem_size = core::mem::size_of::<T>();
    let total_bytes = count_usize
        .checked_mul(elem_size)
        .ok_or("batch byte size overflow")?;
    let start = usize::try_from(ptr).map_err(|_| "negative guest pointer")?;
    let end = start
        .checked_add(total_bytes)
        .ok_or("guest read overflow")?;
    let raw = mem
        .get(start..end)
        .ok_or("guest batch read out of bounds")?;
    out.reserve(count_usize);
    for chunk in raw.chunks_exact(elem_size) {
        let mut item = T::default();
        bytemuck::bytes_of_mut(&mut item).copy_from_slice(chunk);
        out.push(item);
    }
    Ok(())
}

/// Reads an array of `Pod` elements (`count <= max_items`) from guest linear memory.
pub fn read_guest_pod_vec<T: Pod + Default>(
    mem: &[u8],
    ptr: i32,
    count: i32,
    max_items: usize,
) -> Result<Vec<T>, &'static str> {
    let mut out = Vec::new();
    read_guest_pod_into(mem, ptr, count, max_items, &mut out)?;
    Ok(out)
}

/// Encodes a named property assignment (`name + value`) into compact wire bytes.
#[must_use]
pub fn encode_property_assignment(name: &str, value: &ScriptPropertyValue) -> Vec<u8> {
    let mut buf = Vec::with_capacity(16 + name.len());
    push_str(&mut buf, name);
    push_property_value(&mut buf, value);
    buf
}

/// Decodes a single tagged [`ScriptPropertyValue`] from wire bytes.
#[must_use]
pub fn decode_property_value(bytes: &[u8]) -> Option<ScriptPropertyValue> {
    let mut cursor = WireCursor::new(bytes);
    read_property_value(&mut cursor)
}

/// Encodes [`ScriptStateSnapshot`] into compact binary snapshot bytes for `ae_deserialize_fields`.
#[must_use]
pub fn encode_state_snapshot(snapshot: &ScriptStateSnapshot, symbols: &SymbolInterner) -> Vec<u8> {
    let mut valid_entries = Vec::new();
    for (sym, val) in &snapshot.fields {
        if let Some(name) = symbols.resolve(*sym) {
            valid_entries.push((name, val));
        }
    }
    let mut buf = Vec::with_capacity(valid_entries.len() * 24 + 4);
    let count = u32::try_from(valid_entries.len()).unwrap_or(u32::MAX);
    buf.extend_from_slice(&count.to_le_bytes());
    for (name, val) in valid_entries {
        push_str(&mut buf, name);
        push_property_value(&mut buf, val);
    }
    buf
}

/// Decodes binary bytes emitted by guest `ae_serialize_fields` into [`ScriptStateSnapshot`].
#[must_use]
pub fn decode_state_snapshot(
    bytes: &[u8],
    symbols: &mut SymbolInterner,
) -> Option<ScriptStateSnapshot> {
    let mut cursor = WireCursor::new(bytes);
    let count = cursor.read_u32()? as usize;
    if count > 4_096 {
        return None;
    }
    let mut snapshot = ScriptStateSnapshot::new();
    for _ in 0..count {
        let name = cursor.read_str()?;
        let val = read_property_value(&mut cursor)?;
        let sym = symbols.intern(name);
        if !sym.is_invalid() {
            snapshot.insert(sym, val);
        }
    }
    Some(snapshot)
}

/// Decodes binary bytes emitted by guest `ae_describe_properties` into reflected descriptors.
#[must_use]
pub fn decode_property_descriptors(bytes: &[u8]) -> Vec<ScriptPropertyDescriptor> {
    let mut cursor = WireCursor::new(bytes);
    let Some(count) = cursor.read_u32() else {
        return Vec::new();
    };
    let capped = (count as usize).min(1_024);
    let mut descriptors = Vec::with_capacity(capped);
    for _ in 0..capped {
        let Some(name) = cursor.read_str().map(str::to_owned) else {
            break;
        };
        let Some(group_raw) = cursor.read_str() else {
            break;
        };
        let group = (!group_raw.is_empty()).then(|| group_raw.to_owned());
        let Some(kind_tag) = cursor.read_u8() else {
            break;
        };
        let Some(kind) = decode_property_kind(&mut cursor, kind_tag) else {
            break;
        };
        let Some(default_value) = read_property_value(&mut cursor) else {
            break;
        };
        let Some(has_range) = cursor.read_u8() else {
            break;
        };
        let range = if has_range != 0 {
            let Some(min_v) = cursor.read_f32() else {
                break;
            };
            let Some(max_v) = cursor.read_f32() else {
                break;
            };
            (min_v.is_finite() && max_v.is_finite()).then_some([min_v, max_v])
        } else {
            None
        };
        let Some(has_step) = cursor.read_u8() else {
            break;
        };
        let step = if has_step != 0 {
            cursor.read_f32().filter(|v| v.is_finite())
        } else {
            None
        };
        let Some(tooltip_raw) = cursor.read_str() else {
            break;
        };
        let tooltip = (!tooltip_raw.is_empty()).then(|| tooltip_raw.to_owned());
        descriptors.push(ScriptPropertyDescriptor {
            name,
            group,
            kind,
            default_value,
            range,
            step,
            tooltip,
        });
    }
    descriptors
}

fn decode_property_kind(cursor: &mut WireCursor<'_>, tag: u8) -> Option<ScriptPropertyKind> {
    match tag {
        VAL_TAG_BOOL => Some(ScriptPropertyKind::Bool),
        VAL_TAG_INT => Some(ScriptPropertyKind::Int),
        VAL_TAG_FLOAT => Some(ScriptPropertyKind::Float),
        VAL_TAG_VEC3 => Some(ScriptPropertyKind::Vec3),
        VAL_TAG_COLOR_RGBA => Some(ScriptPropertyKind::ColorRgba),
        VAL_TAG_ENTITY_GUID => Some(ScriptPropertyKind::EntityGuid),
        VAL_TAG_ASSET_PATH => Some(ScriptPropertyKind::AssetPath),
        KIND_TAG_ENUM => {
            let count = (cursor.read_u16()? as usize).min(256);
            let mut variants = Vec::with_capacity(count);
            for _ in 0..count {
                variants.push(cursor.read_str()?.to_owned());
            }
            Some(ScriptPropertyKind::Enum { variants })
        }
        _ => None,
    }
}

fn push_str(buf: &mut Vec<u8>, s: &str) {
    let len = u16::try_from(s.len()).unwrap_or(u16::MAX);
    buf.extend_from_slice(&len.to_le_bytes());
    buf.extend_from_slice(&s.as_bytes()[..len as usize]);
}

fn push_property_value(buf: &mut Vec<u8>, value: &ScriptPropertyValue) {
    match value {
        ScriptPropertyValue::Bool(v) => {
            buf.push(VAL_TAG_BOOL);
            buf.push(u8::from(*v));
        }
        ScriptPropertyValue::Int(v) => {
            buf.push(VAL_TAG_INT);
            buf.extend_from_slice(&v.to_le_bytes());
        }
        ScriptPropertyValue::Float(v) => {
            buf.push(VAL_TAG_FLOAT);
            buf.extend_from_slice(&v.to_le_bytes());
        }
        ScriptPropertyValue::Vec3(v) => {
            buf.push(VAL_TAG_VEC3);
            for c in v {
                buf.extend_from_slice(&c.to_le_bytes());
            }
        }
        ScriptPropertyValue::ColorRgba(v) => {
            buf.push(VAL_TAG_COLOR_RGBA);
            for c in v {
                buf.extend_from_slice(&c.to_le_bytes());
            }
        }
        ScriptPropertyValue::EntityGuid(guid) => {
            buf.push(VAL_TAG_ENTITY_GUID);
            buf.extend_from_slice(&guid.to_le_bytes());
        }
        ScriptPropertyValue::AssetPath(path) => {
            buf.push(VAL_TAG_ASSET_PATH);
            push_str(buf, path);
        }
        ScriptPropertyValue::Enum { selected } => {
            buf.push(KIND_TAG_ENUM);
            buf.extend_from_slice(&selected.to_le_bytes());
        }
    }
}

fn read_property_value(cursor: &mut WireCursor<'_>) -> Option<ScriptPropertyValue> {
    let tag = cursor.read_u8()?;
    match tag {
        VAL_TAG_BOOL => Some(ScriptPropertyValue::Bool(cursor.read_u8()? != 0)),
        VAL_TAG_INT => Some(ScriptPropertyValue::Int(cursor.read_i64()?)),
        VAL_TAG_FLOAT => Some(ScriptPropertyValue::Float(cursor.read_f32()?)),
        VAL_TAG_VEC3 => Some(ScriptPropertyValue::Vec3([
            cursor.read_f32()?,
            cursor.read_f32()?,
            cursor.read_f32()?,
        ])),
        VAL_TAG_COLOR_RGBA => Some(ScriptPropertyValue::ColorRgba([
            cursor.read_f32()?,
            cursor.read_f32()?,
            cursor.read_f32()?,
            cursor.read_f32()?,
        ])),
        VAL_TAG_ENTITY_GUID => Some(ScriptPropertyValue::EntityGuid(EntityGuid::from_le_bytes(
            cursor.read_bytes16()?,
        ))),
        VAL_TAG_ASSET_PATH => Some(ScriptPropertyValue::AssetPath(
            cursor.read_str()?.to_owned(),
        )),
        KIND_TAG_ENUM => Some(ScriptPropertyValue::Enum {
            selected: cursor.read_u32()?,
        }),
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
        std::str::from_utf8(raw).ok()
    }
}

/// Decodes a numeric C-ABI key identifier into `ae_input::KeyCode`.
#[must_use]
pub const fn keycode_from_abi(code: u32) -> Option<KeyCode> {
    match code {
        1 => Some(KeyCode::KeyA),
        2 => Some(KeyCode::KeyB),
        3 => Some(KeyCode::KeyC),
        4 => Some(KeyCode::KeyD),
        5 => Some(KeyCode::KeyE),
        6 => Some(KeyCode::KeyF),
        7 => Some(KeyCode::KeyG),
        8 => Some(KeyCode::KeyH),
        9 => Some(KeyCode::KeyI),
        10 => Some(KeyCode::KeyJ),
        11 => Some(KeyCode::KeyK),
        12 => Some(KeyCode::KeyL),
        13 => Some(KeyCode::KeyM),
        14 => Some(KeyCode::KeyN),
        15 => Some(KeyCode::KeyO),
        16 => Some(KeyCode::KeyP),
        17 => Some(KeyCode::KeyQ),
        18 => Some(KeyCode::KeyR),
        19 => Some(KeyCode::KeyS),
        20 => Some(KeyCode::KeyT),
        21 => Some(KeyCode::KeyU),
        22 => Some(KeyCode::KeyV),
        23 => Some(KeyCode::KeyW),
        24 => Some(KeyCode::KeyX),
        25 => Some(KeyCode::KeyY),
        26 => Some(KeyCode::KeyZ),
        30 => Some(KeyCode::Digit0),
        31 => Some(KeyCode::Digit1),
        32 => Some(KeyCode::Digit2),
        33 => Some(KeyCode::Digit3),
        34 => Some(KeyCode::Digit4),
        35 => Some(KeyCode::Digit5),
        36 => Some(KeyCode::Digit6),
        37 => Some(KeyCode::Digit7),
        38 => Some(KeyCode::Digit8),
        39 => Some(KeyCode::Digit9),
        40 => Some(KeyCode::Space),
        41 => Some(KeyCode::Enter),
        42 => Some(KeyCode::Escape),
        43 => Some(KeyCode::Tab),
        44 => Some(KeyCode::Backspace),
        45 => Some(KeyCode::ShiftLeft),
        46 => Some(KeyCode::ShiftRight),
        47 => Some(KeyCode::ControlLeft),
        48 => Some(KeyCode::ControlRight),
        49 => Some(KeyCode::AltLeft),
        50 => Some(KeyCode::AltRight),
        51 => Some(KeyCode::ArrowUp),
        52 => Some(KeyCode::ArrowDown),
        53 => Some(KeyCode::ArrowLeft),
        54 => Some(KeyCode::ArrowRight),
        61 => Some(KeyCode::F1),
        62 => Some(KeyCode::F2),
        63 => Some(KeyCode::F3),
        64 => Some(KeyCode::F4),
        65 => Some(KeyCode::F5),
        66 => Some(KeyCode::F6),
        67 => Some(KeyCode::F7),
        68 => Some(KeyCode::F8),
        69 => Some(KeyCode::F9),
        70 => Some(KeyCode::F10),
        71 => Some(KeyCode::F11),
        72 => Some(KeyCode::F12),
        _ => None,
    }
}

/// Decodes a numeric C-ABI mouse button identifier into `ae_input::MouseButton`.
#[must_use]
pub const fn mouse_button_from_abi(code: u32) -> Option<MouseButton> {
    match code {
        0 => Some(MouseButton::Left),
        1 => Some(MouseButton::Right),
        2 => Some(MouseButton::Middle),
        3 => Some(MouseButton::Back),
        4 => Some(MouseButton::Forward),
        _ => None,
    }
}
