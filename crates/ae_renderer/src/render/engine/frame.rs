// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Frame Rendering Pipeline Sub-module.
//!
//! Coordinates the frame rendering lifecycle: viewport resizing, shadow cascades,
//! main forward geometry passes, post-processing bloom, selection outlines, and Iris UI.

pub mod forward;
pub mod forward_transparent;
pub mod forward_types;
pub mod outline;
pub mod pipeline;
pub mod prepass;
pub mod shadow;

pub use forward::*;
pub use forward_types::*;
pub use pipeline::*;
