// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Safe `#![no_std]` wrappers for physics, rendering/camera/audio/UI components, keyboard/mouse/action
//! inputs, `#[track_caller]` console logging, and 3D debug wireframe shapes.

use crate::ffi::{self, LightParams, RaycastHit};
use crate::world::{Entity, intern};

/// Keyboard key codes matching `ae_scripting_wasm::keycode_from_abi`.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyCode {
    /// Letter `A` key (`1`).
    A = 1,
    /// Letter `B` key (`2`).
    B = 2,
    /// Letter `C` key (`3`).
    C = 3,
    /// Letter `D` key (`4`).
    D = 4,
    /// Letter `E` key (`5`).
    E = 5,
    /// Letter `F` key (`6`).
    F = 6,
    /// Letter `G` key (`7`).
    G = 7,
    /// Letter `H` key (`8`).
    H = 8,
    /// Letter `I` key (`9`).
    I = 9,
    /// Letter `J` key (`10`).
    J = 10,
    /// Letter `K` key (`11`).
    K = 11,
    /// Letter `L` key (`12`).
    L = 12,
    /// Letter `M` key (`13`).
    M = 13,
    /// Letter `N` key (`14`).
    N = 14,
    /// Letter `O` key (`15`).
    O = 15,
    /// Letter `P` key (`16`).
    P = 16,
    /// Letter `Q` key (`17`).
    Q = 17,
    /// Letter `R` key (`18`).
    R = 18,
    /// Letter `S` key (`19`).
    S = 19,
    /// Letter `T` key (`20`).
    T = 20,
    /// Letter `U` key (`21`).
    U = 21,
    /// Letter `V` key (`22`).
    V = 22,
    /// Letter `W` key (`23`).
    W = 23,
    /// Letter `X` key (`24`).
    X = 24,
    /// Letter `Y` key (`25`).
    Y = 25,
    /// Letter `Z` key (`26`).
    Z = 26,
    /// Number row `0` key (`30`).
    Digit0 = 30,
    /// Number row `1` key (`31`).
    Digit1 = 31,
    /// Number row `2` key (`32`).
    Digit2 = 32,
    /// Number row `3` key (`33`).
    Digit3 = 33,
    /// Number row `4` key (`34`).
    Digit4 = 34,
    /// Number row `5` key (`35`).
    Digit5 = 35,
    /// Number row `6` key (`36`).
    Digit6 = 36,
    /// Number row `7` key (`37`).
    Digit7 = 37,
    /// Number row `8` key (`38`).
    Digit8 = 38,
    /// Number row `9` key (`39`).
    Digit9 = 39,
    /// Space bar (`40`).
    Space = 40,
    /// Enter / Return key (`41`).
    Enter = 41,
    /// Escape key (`42`).
    Escape = 42,
    /// Tab key (`43`).
    Tab = 43,
    /// Backspace key (`44`).
    Backspace = 44,
    /// Left Shift key (`45`).
    ShiftLeft = 45,
    /// Right Shift key (`46`).
    ShiftRight = 46,
    /// Left Control key (`47`).
    ControlLeft = 47,
    /// Right Control key (`48`).
    ControlRight = 48,
    /// Left Alt key (`49`).
    AltLeft = 49,
    /// Right Alt key (`50`).
    AltRight = 50,
    /// Up arrow key (`51`).
    ArrowUp = 51,
    /// Down arrow key (`52`).
    ArrowDown = 52,
    /// Left arrow key (`53`).
    ArrowLeft = 53,
    /// Right arrow key (`54`).
    ArrowRight = 54,
    /// Function key `F1` (`61`).
    F1 = 61,
    /// Function key `F2` (`62`).
    F2 = 62,
    /// Function key `F3` (`63`).
    F3 = 63,
    /// Function key `F4` (`64`).
    F4 = 64,
    /// Function key `F5` (`65`).
    F5 = 65,
    /// Function key `F6` (`66`).
    F6 = 66,
    /// Function key `F7` (`67`).
    F7 = 67,
    /// Function key `F8` (`68`).
    F8 = 68,
    /// Function key `F9` (`69`).
    F9 = 69,
    /// Function key `F10` (`70`).
    F10 = 70,
    /// Function key `F11` (`71`).
    F11 = 71,
    /// Function key `F12` (`72`).
    F12 = 72,
}

/// Mouse buttons matching `ae_scripting_wasm::mouse_button_from_abi`.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseButton {
    /// Primary left mouse button (`0`).
    Left = 0,
    /// Secondary right mouse button (`1`).
    Right = 1,
    /// Middle wheel button (`2`).
    Middle = 2,
    /// Mouse side back button (`3`).
    Back = 3,
    /// Mouse side forward button (`4`).
    Forward = 4,
}

/// Sets linear physics velocity `[vx, vy, vz]` on `entity`.
pub fn set_velocity(entity: impl Into<Entity>, vx: f32, vy: f32, vz: f32) {
    ffi::ae_set_velocity(entity.into().0, vx, vy, vz);
}

/// Adds continuous force `[fx, fy, fz]` to rigidbody on `entity`.
pub fn add_force(entity: impl Into<Entity>, fx: f32, fy: f32, fz: f32) {
    ffi::ae_add_force(entity.into().0, fx, fy, fz);
}

/// Applies instantaneous physics impulse `[ix, iy, iz]` on `entity`.
pub fn apply_impulse(entity: impl Into<Entity>, ix: f32, iy: f32, iz: f32) {
    ffi::ae_apply_impulse(entity.into().0, ix, iy, iz);
}

/// Sets angular velocity `[wx, wy, wz]` on `entity`.
pub fn set_angular_velocity(entity: impl Into<Entity>, wx: f32, wy: f32, wz: f32) {
    ffi::ae_set_angular_velocity(entity.into().0, wx, wy, wz);
}

/// Displaces a kinematic character controller (`dx, dy, dz`).
pub fn move_character(entity: impl Into<Entity>, dx: f32, dy: f32, dz: f32) {
    ffi::ae_move_character(entity.into().0, dx, dy, dz);
}

/// Reads current linear velocity `[vx, vy, vz]` for `entity`.
#[must_use]
pub fn get_linear_velocity(entity: impl Into<Entity>) -> Option<[f32; 3]> {
    let mut out = [0.0_f32; 3];
    ffi::get_linear_velocity_raw(entity.into().0, &mut out).then_some(out)
}

/// Casts a synchronous physics ray and returns the closest hit if intersected within `max_dist`.
#[must_use]
pub fn physics_raycast(
    origin: [f32; 3],
    direction: [f32; 3],
    max_dist: f32,
    exclude_entity: impl Into<Entity>,
    exclude_sensors: bool,
) -> Option<RaycastHit> {
    let mut hit = RaycastHit::default();
    ffi::physics_raycast_raw(
        origin,
        direction,
        max_dist,
        exclude_entity.into().0,
        i32::from(exclude_sensors),
        &mut hit,
    )
    .then_some(hit)
}

/// Queries all physics colliders overlapping the given sphere into `out_entities`.
pub fn physics_overlap_sphere(
    center: [f32; 3],
    radius: f32,
    exclude_sensors: bool,
    out_entities: &mut [Entity],
) -> usize {
    let cap = i32::try_from(out_entities.len()).unwrap_or(i32::MAX);
    let n = ffi::physics_overlap_sphere_raw(
        center,
        radius,
        i32::from(exclude_sensors),
        out_entities.as_mut_ptr().cast::<u64>(),
        cap,
    );
    usize::try_from(n).unwrap_or(0)
}

/// Sets entity visibility flag.
pub fn set_visible(entity: impl Into<Entity>, visible: bool) {
    ffi::ae_set_visible(entity.into().0, i32::from(visible));
}

/// Updates point/directional light tint `[r, g, b]` and scalar `intensity`.
pub fn set_light_params(entity: impl Into<Entity>, rgb: [f32; 3], intensity: f32) {
    ffi::ae_set_light_params(entity.into().0, rgb[0], rgb[1], rgb[2], intensity);
}

/// Reads current [`LightParams`] of `entity`.
#[must_use]
pub fn get_light_params(entity: impl Into<Entity>) -> Option<LightParams> {
    let mut out = LightParams::default();
    ffi::get_light_params_raw(entity.into().0, &mut out).then_some(out)
}

/// Updates PBR material scalar/color channels (`albedo`, `metallic`, `roughness`, `emissive`).
pub fn set_pbr_params(
    entity: impl Into<Entity>,
    albedo: [f32; 4],
    metallic: f32,
    roughness: f32,
    emissive_rgb: [f32; 3],
    emissive_intensity: f32,
) {
    ffi::set_pbr_params_raw(
        entity.into().0,
        albedo,
        metallic,
        roughness,
        emissive_rgb,
        emissive_intensity,
    );
}

/// Updates camera vertical FOV in degrees.
pub fn set_camera_fov(entity: impl Into<Entity>, fov_y_degrees: f32) {
    ffi::ae_set_camera_fov(entity.into().0, fov_y_degrees);
}

/// Reads camera vertical FOV in degrees, or `None` if no camera rig is present.
#[must_use]
pub fn get_camera_fov(entity: impl Into<Entity>) -> Option<f32> {
    let v = ffi::ae_get_camera_fov(entity.into().0);
    (v > 0.0).then_some(v)
}

/// Updates UTF-8 text displayed by an in-game ECS UI text widget.
pub fn set_ui_text(entity: impl Into<Entity>, text: &str) {
    ffi::set_ui_text_raw(entity.into().0, text.as_bytes());
}

/// Sets normalized `[0.0, 1.0]` UI progress bar fill on `entity`.
pub fn set_ui_progress(entity: impl Into<Entity>, value: f32) {
    ffi::ae_set_ui_progress(entity.into().0, value);
}

/// Plays a spatial/one-shot audio asset (`clip_path`) with `volume` and `pitch`.
pub fn play_audio(clip_path: &str, volume: f32, pitch: f32) {
    ffi::ae_play_audio(intern(clip_path), volume, pitch);
}

/// Computes deterministic non-zero FNV-1a 64-bit audio channel ID (`0` when empty).
#[must_use]
pub const fn audio_channel_id(channel: &str) -> u64 {
    let bytes = channel.as_bytes();
    let mut start = 0usize;
    let mut end = bytes.len();
    while start < end && bytes[start].is_ascii_whitespace() {
        start += 1;
    }
    while end > start && bytes[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    if start >= end {
        return 0;
    }
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let mut idx = start;
    while idx < end {
        hash ^= bytes[idx] as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
        idx += 1;
    }
    if hash == 0 { 1 } else { hash }
}

/// Starts or replaces playback on named `channel` with `clip_path`, gain, pitch, and optional loop.
pub fn play_audio_channel(channel: &str, clip_path: &str, volume: f32, pitch: f32, looped: bool) {
    let ch_id = audio_channel_id(channel);
    if ch_id != 0 {
        ffi::ae_play_audio_channel(ch_id, intern(clip_path), volume, pitch, i32::from(looped));
    }
}

/// Stops any active playback on named `channel`.
pub fn stop_audio_channel(channel: &str) {
    let ch_id = audio_channel_id(channel);
    if ch_id != 0 {
        ffi::ae_stop_audio_channel(ch_id);
    }
}

/// Modulates active volume `[0.0, 4.0]` on named `channel` without restarting playback.
pub fn set_audio_channel_volume(channel: &str, volume: f32) {
    let ch_id = audio_channel_id(channel);
    if ch_id != 0 {
        ffi::ae_set_audio_channel_volume(ch_id, volume);
    }
}

/// Modulates active pitch/speed `[0.05, 8.0]` on named `channel` without restarting playback.
pub fn set_audio_channel_pitch(channel: &str, pitch: f32) {
    let ch_id = audio_channel_id(channel);
    if ch_id != 0 {
        ffi::ae_set_audio_channel_pitch(ch_id, pitch);
    }
}

/// Returns `true` when named `channel` is currently active honoring intra-tick writes.
#[must_use]
pub fn is_audio_channel_playing(channel: &str) -> bool {
    let ch_id = audio_channel_id(channel);
    ch_id != 0 && ffi::ae_is_audio_channel_playing(ch_id) != 0
}

/// Emits a named gameplay event (`event_name`) with scalar float payload.
pub fn emit_named_event(event_name: &str, payload: f32) {
    ffi::ae_emit_named_event(intern(event_name), payload);
}

/// Requests mouse cursor grab/lock state for first-person or orbit gameplay.
pub fn set_cursor_locked(locked: bool) {
    ffi::ae_set_cursor_locked(i32::from(locked));
}

/// Returns `true` while logical input action `action` is held.
#[must_use]
pub fn is_action_pressed(action: &str) -> bool {
    ffi::ae_is_action_pressed(intern(action)) != 0
}

/// Returns `true` on the frame logical input action `action` transitioned to pressed.
#[must_use]
pub fn is_action_just_pressed(action: &str) -> bool {
    ffi::ae_is_action_just_pressed(intern(action)) != 0
}

/// Returns `true` on the frame logical input action `action` was released.
#[must_use]
pub fn is_action_just_released(action: &str) -> bool {
    ffi::ae_is_action_just_released(intern(action)) != 0
}

/// Queries analog logical axis (`[-1.0, 1.0]`).
#[must_use]
pub fn get_axis(axis: &str) -> f32 {
    ffi::ae_get_axis(intern(axis))
}

/// Returns `true` while physical keyboard `key` is held.
#[must_use]
pub fn is_key_pressed(key: KeyCode) -> bool {
    ffi::ae_is_key_pressed(key as u32) != 0
}

/// Returns `true` on the frame physical keyboard `key` was pressed.
#[must_use]
pub fn is_key_just_pressed(key: KeyCode) -> bool {
    ffi::ae_is_key_just_pressed(key as u32) != 0
}

/// Returns `true` while mouse `button` is pressed.
#[must_use]
pub fn is_mouse_button_pressed(button: MouseButton) -> bool {
    ffi::ae_is_mouse_button_pressed(button as u32) != 0
}

#[track_caller]
fn emit_log(level: i32, msg: &str) {
    let loc = core::panic::Location::caller();
    ffi::log_at_raw(level, msg.as_bytes(), loc.file().as_bytes(), loc.line());
}

/// Emits an Info log entry automatically tagged with caller source file and line via `#[track_caller]`.
#[track_caller]
pub fn log_info(msg: &str) {
    emit_log(0, msg);
}

/// Emits a Warning log entry automatically tagged with caller source file and line via `#[track_caller]`.
#[track_caller]
pub fn log_warn(msg: &str) {
    emit_log(1, msg);
}

/// Emits an Error log entry automatically tagged with caller source file and line via `#[track_caller]`.
#[track_caller]
pub fn log_error(msg: &str) {
    emit_log(2, msg);
}

/// Immediate-mode single-frame 3D wireframe debug drawing primitives.
pub mod debug {
    use crate::ffi;

    /// Queues a colored 3D line segment from `start` to `end` for the active frame.
    pub fn draw_line(start: [f32; 3], end: [f32; 3], rgb: [f32; 3]) {
        ffi::debug_draw_line_raw(start, end, rgb);
    }

    /// Queues a wireframe debug sphere centered at `center` with `radius` and `rgb` tint.
    pub fn draw_sphere(center: [f32; 3], radius: f32, rgb: [f32; 3]) {
        ffi::ae_debug_draw_sphere(
            center[0], center[1], center[2], radius, rgb[0], rgb[1], rgb[2],
        );
    }
}
