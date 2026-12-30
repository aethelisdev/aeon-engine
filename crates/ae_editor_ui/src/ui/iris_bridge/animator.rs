// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Animator Graph, Blend Space, Clip Override & Rig/JointMask Editor (`PanelId::Animator`)
//!
//! Pure declarative Iris UI state-machine graph studio supporting hierarchical sub-machine
//! breadcrumbs, live Play runtime linking, bidirectional parallel transition arrows, `Mute`/`Solo`
//! debug toggles, compiler diagnostic badges, 2D Delaunay blend spaces, clip overrides, and
//! humanoid `RigAvatar` / `JointMask` editing with zero production `let` statements.

pub mod blend_space_view;
pub mod graph_canvas;
pub mod graph_edges;
mod graph_nodes;
mod inspector_cards;
pub mod inspector_side;
pub mod layers_params;
pub mod panel;
pub mod rig_mask_panel;
mod starter;
#[cfg(test)]
mod tests;
pub mod toolbar;
pub mod types;

pub use panel::build_animator_panel;
pub use types::{
    ANIMATOR_TAG_PANEL_ROOT, AnimatorPanelState, AnimatorSelection, AnimatorSubView,
    AnimatorUiAction, MachineHubKind, MachineHubLayout,
};
