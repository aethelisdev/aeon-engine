// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Runtime UI execution host: world-anchor projection, debug/a11y sync, input routing,
//! standalone HUD overlay, frame rendering pass, and live draw-stream scratch buffers.

pub(crate) mod anchors;
pub(crate) mod debug;
pub mod external_surfaces;
pub mod input;
#[cfg(test)]
mod input_tests;
pub mod overlay;
pub mod pass;
pub mod stream_ctx;
pub(crate) mod world_ray;

pub use external_surfaces::LIVE_VIEWPORT_SURFACE_ID;
pub use input::RuntimeUiInputState;
pub use overlay::{OverlayRenderConfig, OverlayTouchPhase, RuntimeHudOverlay, RuntimePauseAction};
pub use pass::{
    RuntimeUiRenderTarget, UnifiedRuntimeUiPass, default_ui_widget_registry,
    default_ui_widget_registry_arc, ui_hdr_for_format, ui_quality_tier_from_render_flags,
    world_has_ui_canvas,
};
pub use stream_ctx::is_canvas_group_chain_interactable;
