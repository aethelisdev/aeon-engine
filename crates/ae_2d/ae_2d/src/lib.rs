// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Aeon 2D (`ae_2d`)
//!
//! High-performance, modular 2D engine subsystem for Aeon Engine.
//! Provides instanced sprite rendering, 2D rigid body physics, frame-based flipbook animations,
//! and orthographic camera controls.
//!
//! ## Sub-Ecosystem Architecture
//! - [`core`]: 2D camera, transform, sorting keys, and dimension mode exclusion.
//! - [`renderer`]: WGPU-accelerated instanced sprite pipeline and dynamic batcher.
//! - [`physics`]: Rapier2D rigid body simulation, collision geometry, and raycasting.
//! - [`animation`]: Sprite sheet and flipbook sequence controllers.
//! - [`prelude`]: Commonly used 2D components, systems, and builders.

pub mod overlay;

pub use ae_2d_animation as animation;
pub use ae_2d_core as core;
pub use ae_2d_core::{camera, components, mode};
pub use ae_2d_physics as physics;
pub use ae_2d_render as renderer;
pub use ae_2d_skeleton as skeleton;

#[cfg(test)]
mod tests;

// Re-export common symbols for backwards compatibility
pub use ae_2d_animation::{
    CompiledSpriteClip2D, EvaluatedSprite2DPose, SpriteAnimation, SpriteClip2D, SpriteClipLibrary,
    SpriteEvaluator2D, SpriteFrame2D,
};
pub use ae_2d_core::{
    ActiveDimensionMode, Camera2D, SortMode, SpriteDrawMode, SpriteRenderer, SpriteSortKey,
};
pub use ae_2d_physics::{
    BodyConstraints2D, CharacterController2D, Collider2D, ColliderMaterial2D, ColliderShape2D,
    ConstantForce2D, Effector2D, InterpolationMode2D, Joint2D, JointKind2D, Physics2DSettings,
    Physics2DWorld, PhysicsMaterial2DAsset, RigidBody2D, RigidBodyType2D, Velocity2D,
};
pub use ae_2d_render::{
    Grid2DPipeline, Grid2DUniform, Line2DBatch, Line2DBatcher, Line2DBlendMode, Line2DDrawDesc,
    Line2DPipeline, Line2DSamplerMode, Line2DUniform, Line2DVertex, Mesh2DBatch, Mesh2DBatcher,
    Mesh2DPipeline, Mesh2DVertex, Sprite2DPipeline, SpriteBatch, SpriteBatcher, SpriteInstance,
    SpriteVertex,
};
pub use ae_2d_skeleton::{
    Bone2D, BoneMask2D, BoneTrack2D, FabrikChain2D, MeshSkin2D, PoseBuffer2D, SkeletalClip2DAsset,
    SkeletalClipLibrary2D, SkeletalEvaluator2D, Skeleton2D, SkinnedMesh2DVertex, SpriteMesh2D,
    TwoBoneIk2D,
};
pub use overlay::{
    Grid2DOverlay, Interleaved2DItem, Interleaved2DKind, Line2DStaticCache, Prepare2DFrameParams,
    Sprite2DOverlay, Sprite2DSystem, build_interleaved_2d_queue, collect_world_lines_2d,
    collect_world_lines_2d_cached, collect_world_skinned_meshes, collect_world_sprites,
    configure_2d_camera,
};

/// Convenient common imports for 2D development with Aeon Engine.
pub mod prelude {
    pub use ae_2d_animation::{
        CompiledSpriteClip2D, EvaluatedSprite2DPose, SpriteAnimation, SpriteClip2D,
        SpriteClipLibrary, SpriteEvaluator2D, SpriteFrame2D,
    };
    pub use ae_2d_core::{
        ActiveDimensionMode, Camera2D, SortMode, SpriteDrawMode, SpriteRenderer, SpriteSortKey,
    };
    pub use ae_2d_physics::{
        BodyConstraints2D, CharacterController2D, Collider2D, ColliderMaterial2D, ColliderShape2D,
        ConstantForce2D, Effector2D, InterpolationMode2D, Joint2D, JointKind2D, Physics2DSettings,
        Physics2DWorld, PhysicsMaterial2DAsset, RigidBody2D, RigidBodyType2D, Velocity2D,
    };
    pub use ae_2d_render::{
        Mesh2DBatch, Mesh2DBatcher, Mesh2DPipeline, Mesh2DVertex, Sprite2DPipeline, SpriteBatch,
        SpriteBatcher, SpriteInstance, SpriteVertex,
    };
    pub use ae_2d_skeleton::{
        Bone2D, BoneMask2D, MeshSkin2D, PoseBuffer2D, SkeletalClip2DAsset, SkeletalClipLibrary2D,
        SkeletalEvaluator2D, Skeleton2D, SpriteMesh2D, TwoBoneIk2D,
    };
}
