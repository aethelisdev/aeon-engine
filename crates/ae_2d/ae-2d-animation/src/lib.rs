// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! `ae-2d-animation` - 2D Sprite Clips (`.aeanim2d`), Compiled Evaluators, and Flipbook Animation.
//!
//! Provides both lightweight frame-based flipbook sequencing (`SpriteAnimation`) and compiled,
//! string-free animator integration (`SpriteClip2D`, `CompiledSpriteClip2D`, `SpriteEvaluator2D`)
//! combining discrete `winner-takes-all` visual frame selection with weighted smooth property curves.

pub mod clip_2d;
pub mod compiled_clip;
pub mod evaluator;
pub mod flipbook;

#[cfg(test)]
mod sprite_clip_tests;
#[cfg(test)]
mod tests;

pub use clip_2d::{
    SPRITE_CLIP_2D_EXTENSION, SPRITE_CLIP_2D_FORMAT_VERSION, SpriteClip2D, SpriteColorCurves,
    SpriteFrame2D, SyncMarker2D, Transform2DCurves,
};
pub use compiled_clip::{
    CompiledSpriteClip2D, CompiledSpriteColorCurves, CompiledSpriteFrame2D, CompiledSyncMarker2D,
    CompiledTransform2DCurves, SpriteClipLibrary,
};
pub use evaluator::{
    AUTHORED_POS_X, AUTHORED_POS_Y, AUTHORED_ROTATION, AUTHORED_SCALE_X, AUTHORED_SCALE_Y,
    EvaluatedSprite2DPose, SpriteColorSample, SpriteEvaluator2D, SyncMarkerSample,
    Transform2DSample,
};
pub use flipbook::SpriteAnimation;
