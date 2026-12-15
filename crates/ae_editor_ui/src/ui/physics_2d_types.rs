// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 2D Physics Editor UI Context & Action Contracts
//!
//! Typed, read-only frame context (`EditorPhysics2DContext`) and discrete editor action intents
//! (`Physics2DUiAction`) decoupling `ae_editor_ui` from `ae_editor_app` / `ae_2d::physics` host
//! state while maintaining strict Single-Source-of-Truth ownership.

use ae_2d_physics::{Physics2DDebugOptions, Physics2DDebugStats};
use ae_plugin_api::{AssetGuid, Physics2DSettings, PhysicsMaterial2DAsset};

/// Actions emitted by 2D physics inspector cards, Preferences (`Physics 2D`), and viewport debug HUD.
#[derive(Debug, Clone)]
pub enum Physics2DUiAction {
    /// Replaces project-wide `Physics2DSettings` stored in `CoreWorld::resources`.
    UpdateSettings(Box<Physics2DSettings>),
    /// Inserts or updates a shared 2D material asset and bumps its hot-reload revision.
    UpsertMaterial {
        /// Unique asset GUID identifying the shared physics material.
        guid: AssetGuid,
        /// Edited material properties applied cleanly across referencing colliders.
        asset: PhysicsMaterial2DAsset,
    },
    /// Deletes a shared 2D material asset entry from `Physics2DSettings::materials`.
    RemoveMaterial(AssetGuid),
    /// Replaces active 2D physics debug wireframe/contact/sleep overlay toggles in the host session.
    UpdateDebugOptions(Physics2DDebugOptions),
    /// Recomputes `local_anchor_b` / offset from world placements on `entity`'s [`ae_plugin_api::Joint2D`].
    AutoConfigureJointAnchor2D(ae_ecs::Entity),
    /// Extracts simplified Marching-Squares alpha contours from `entity`'s sprite texture into [`ae_plugin_api::Collider2D`].
    GenerateSpriteOutline2D(ae_ecs::Entity),
}

/// Read-only 2D physics settings, debugger toggles, and live solver telemetry injected per UI frame.
#[derive(Clone, Copy, Default)]
pub struct EditorPhysics2DContext<'a> {
    /// Active world `Physics2DSettings` resource when present.
    pub settings: Option<&'a Physics2DSettings>,
    /// Active 2D physics viewport debug visualization toggles.
    pub debug_options: Option<&'a Physics2DDebugOptions>,
    /// Live 2D physics solver counters from the most recent frame extract.
    pub debug_stats: Option<Physics2DDebugStats>,
}
