// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure declarative `LineRenderer` Inspector card uniting `CurveEditor`, `GradientEditor`,
//! conditional rendering/shadow/join properties, and persistent mesh/collider bake actions.

pub mod advanced;
pub mod card;
pub mod editors;
pub mod mapping;

#[cfg(test)]
mod tests;

pub use card::{draw_line_renderer_card, draw_line_renderer_card_with_state};
