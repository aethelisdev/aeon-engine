// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! 2D collider shape builders (`shapes`), chunked `CompositeGrid` caching (`composite`),
//! and `1/256` fixed-point contour extraction (`composite_contour`).

pub mod composite;
pub mod composite_contour;
pub mod shapes;

pub use composite::{CompositeGridCache2D, build_composite_chunk_shape};
pub use shapes::{ShapeBuildError2D, ShapeScaleCache2D, build_rapier_shape};
