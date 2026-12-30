// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Engine-facing 2D sprite, skinned mesh, ribbon line, and analytical grid overlay modules.

pub mod lines_2d;
pub mod sprite_quads;
pub mod system;

pub use lines_2d::{
    Interleaved2DItem, Interleaved2DKind, Line2DStaticCache, build_interleaved_2d_queue,
    collect_world_lines_2d, collect_world_lines_2d_cached, is_renderable_2d_line,
    is_static_cacheable_2d, line_2d_blend_mode, line_2d_uniform_from_component,
    line_2d_view_params, split_line_2d_transform,
};
pub use sprite_quads::{SpriteTransform2D, emit_sprite_draw_items};
pub use system::{
    Grid2DOverlay, Prepare2DFrameParams, Sprite2DOverlay, Sprite2DSystem,
    build_skinned_mesh_draw_item, collect_world_skinned_meshes, collect_world_skinned_meshes_into,
    collect_world_sprites, collect_world_sprites_into, configure_2d_camera,
};
