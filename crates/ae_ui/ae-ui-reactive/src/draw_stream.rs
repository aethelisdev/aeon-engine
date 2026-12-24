// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless, backend-agnostic resolved UI draw stream (`ResolvedUiDrawStream`) emitted from
//! solved layout snapshots and ECS UI components without GPU or windowing dependencies.
//!
//! Designed for canonical JSON snapshot testing (`U2.4`), `wgpu` pass-splitting batching
//! (`U4.1a`), and per-canvas parallel paint recording (`U8.3`).

pub mod builder;
mod effects_emit;
pub mod emitters;
mod surface_emit;
pub mod types;

pub use builder::{
    UiDrawStreamContext, build_resolved_draw_stream, build_resolved_draw_stream_profiled,
};
pub use types::{
    ResolvedUiClipRect, ResolvedUiDrawItem, ResolvedUiDrawStream, ResolvedUiInlineIcon,
    ResolvedUiQuad, ResolvedUiTextLink, ResolvedUiTextRun, ResolvedUiTriangle, canonicalize_f32,
    hit_test_text_link,
};
