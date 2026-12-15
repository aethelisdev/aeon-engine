// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Animation Timeline Studio Subsystem (`iris_bridge::timeline`)
//!
//! Provides the 100% GPU SDF hardware-accelerated Animation Timeline Studio panel
//! for Aeon Engine, utilizing decoupled Retained UI trees, responsive transport controls,
//! adaptive time rulers, and interactive scrubbing.

pub mod curve_editor;
pub mod lanes;
pub mod panel;
pub mod ruler;
pub mod sprite_strip;
mod starter;
#[cfg(test)]
mod tests;
pub mod transport;
pub mod types;

pub use curve_editor::build_fcurve_editor_view;
pub use lanes::{
    CHANNEL_LANE_HEIGHT, MAX_VISIBLE_LANES, build_dope_sheet_lanes, build_shared_authoring_lanes,
    refresh_lanes_playhead_live,
};
pub use panel::{build_timeline_panel, build_timeline_studio_panel};
pub use ruler::{build_ruler_and_scrubber, refresh_scrubber_live};
pub use sprite_strip::{build_sprite_2d_strip_view, build_timeline_selection_inspector};
pub use transport::{
    SPEED_PRESETS, TRANSPORT_TOOLBAR_HEIGHT, build_studio_sub_toolbar, build_transport_toolbar,
    render_clip_badge, render_loop_pill, render_time_readout, render_transport_button,
    update_time_readout_live,
};
pub use types::{
    DEFAULT_RULER_HEIGHT, DEFAULT_SCRUBBER_HEIGHT, TIMELINE_SIDEBAR_WIDTH, TIMELINE_TAG_CLIP_BADGE,
    TIMELINE_TAG_LANES_PLAYHEAD, TIMELINE_TAG_LOOP, TIMELINE_TAG_PANEL_ROOT,
    TIMELINE_TAG_PLAY_PAUSE, TIMELINE_TAG_PLAYHEAD_CAP, TIMELINE_TAG_RULER_ROOT,
    TIMELINE_TAG_SCRUBBER_PLAYHEAD, TIMELINE_TAG_SCRUBBER_TRACK, TIMELINE_TAG_STEP_BACK,
    TIMELINE_TAG_STEP_FWD, TIMELINE_TAG_STOP, TIMELINE_TAG_TAB_CURVE, TIMELINE_TAG_TAB_DOPE,
    TIMELINE_TAG_TAB_SPRITE2D, TIMELINE_TAG_TIME_READOUT, TIMELINE_TAG_TIME_READOUT_TEXT,
    TIMELINE_TAG_TOGGLE_RM_GIZMO, TimelineClipCache, TimelinePanelState, TimelineSelection,
    TimelineState, TimelineViewMode,
};
