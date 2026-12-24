// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Data types, solved geometry snapshots, flow descriptors, and solve inputs for [`UiLayoutSolver`](super::UiLayoutSolver).

use crate::traits::UiTextMeasurer;
use ae_ecs::Entity;
use ae_plugin_api::{
    UiLayoutDirection, UiLayoutGroup, UiLayoutType, UiPadding, UiRect, UiRenderTransform,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Resolves the effective reading direction from the primary [`ae_plugin_api::UiCanvas`]
/// inside `world`, falling back to [`UiLayoutDirection::Ltr`].
#[must_use]
pub fn resolve_primary_canvas_direction(world: &ae_ecs::World) -> UiLayoutDirection {
    let mut canvases: Vec<_> = world
        .query::<(ae_ecs::Entity, &ae_plugin_api::UiCanvas)>()
        .iter()
        .map(|(ent, c)| (ent.to_bits().get(), c.direction))
        .collect();
    canvases.sort_by_key(|&(bits, _)| bits);
    match canvases.into_iter().next().map(|(_, dir)| dir) {
        Some(UiLayoutDirection::Rtl) => UiLayoutDirection::Rtl,
        _ => UiLayoutDirection::Ltr,
    }
}

/// Container flow topology solved by [`UiLayoutSolver`](super::UiLayoutSolver).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiLayoutFlowKind {
    /// Horizontal flex row (automatically reverses under [`UiLayoutDirection::Rtl`]).
    #[default]
    Horizontal,
    /// Vertical flex column.
    Vertical,
    /// Multi-column CSS Grid with equal fractional tracks (`columns >= 1`).
    Grid {
        /// Fixed column count along the main horizontal grid track (`>= 1`).
        columns: u16,
    },
    /// Multi-line wrapping horizontal flex flow (automatically reverses row under RTL).
    WrapBox,
    /// Stacked overlay container where flow children align via `Position::Absolute` fill/alignment.
    Overlay,
}

/// Cross-axis alignment inside a flex, wrap, grid, or overlay container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiLayoutAlign {
    /// Aligns items toward the cross-axis start edge.
    Start,
    /// Centers items along the cross axis.
    Center,
    /// Aligns items toward the cross-axis end edge.
    End,
    /// Stretches auto-sized items to fill the cross axis.
    #[default]
    Stretch,
}

/// Main-axis child distribution inside a flex or wrap container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiLayoutJustify {
    /// Packs children toward the main-axis start edge.
    #[default]
    Start,
    /// Centers children along the main axis.
    Center,
    /// Packs children toward the main-axis end edge.
    End,
    /// Distributes equal gaps strictly between children.
    SpaceBetween,
    /// Distributes equal padding around each child.
    SpaceAround,
    /// Distributes identical gaps before, between, and after children.
    SpaceEvenly,
}

/// Extended layout container configuration supporting WrapBox, Overlay, Grid, alignment, and gaps.
///
/// Converted from [`UiLayoutGroup`] when `UiLayoutFlow` is omitted on an entity.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiLayoutFlow {
    /// Container algorithm (`Horizontal`, `Vertical`, `Grid`, `WrapBox`, `Overlay`).
    pub kind: UiLayoutFlowKind,
    /// Main-axis gap between children in logical pixels.
    pub spacing: f32,
    /// Cross-axis gap between wrapped rows or grid rows in logical pixels.
    pub cross_spacing: f32,
    /// Container inner padding.
    pub padding: UiPadding,
    /// Cross-axis child alignment.
    pub align_items: UiLayoutAlign,
    /// Main-axis child distribution.
    pub justify_content: UiLayoutJustify,
    /// Grid column count hint when converting [`UiLayoutType::Grid`] (default `2`).
    pub default_grid_columns: u16,
}

impl Default for UiLayoutFlow {
    fn default() -> Self {
        Self {
            kind: UiLayoutFlowKind::Vertical,
            spacing: 8.0,
            cross_spacing: 8.0,
            padding: UiPadding::uniform(8.0),
            align_items: UiLayoutAlign::Stretch,
            justify_content: UiLayoutJustify::Start,
            default_grid_columns: 2,
        }
    }
}

impl From<&UiLayoutGroup> for UiLayoutFlow {
    fn from(group: &UiLayoutGroup) -> Self {
        let kind = match group.layout_type {
            UiLayoutType::Horizontal => UiLayoutFlowKind::Horizontal,
            UiLayoutType::Vertical => UiLayoutFlowKind::Vertical,
            UiLayoutType::Grid => UiLayoutFlowKind::Grid { columns: 2 },
        };
        Self {
            kind,
            spacing: group.spacing,
            cross_spacing: group.spacing,
            padding: UiPadding {
                left: group.padding[0],
                top: group.padding[1],
                right: group.padding[2],
                bottom: group.padding[3],
            },
            ..Default::default()
        }
    }
}

/// Platform safe-area insets in logical UI pixels (notches, rounded corners, virtual keyboards).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct SafeAreaInsets {
    /// Safe inset from the left screen edge.
    pub left: f32,
    /// Safe inset from the top screen edge.
    pub top: f32,
    /// Safe inset from the right screen edge.
    pub right: f32,
    /// Safe inset from the bottom screen edge.
    pub bottom: f32,
}

/// Resolved layout output for a single UI entity after Taffy/RectTransform + SafeArea + PixelPerfect passes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SolvedNodeLayout {
    /// Target ECS entity ID.
    pub entity: Entity,
    /// Parent ECS entity ID (`None` for the canvas root).
    pub parent: Option<Entity>,
    /// Final resolved screen-space layout rectangle (snapped when `pixel_perfect = true`).
    pub rect: UiRect,
    /// Hit-test bounds expanded by `UiElement::hit_test_padding` (mirrored under RTL).
    pub hit_test_rect: UiRect,
    /// Effective writing/mirroring direction resolved for this node.
    pub resolved_direction: UiLayoutDirection,
    /// Effective opacity combined from local `UiElement.alpha` and ancestor `UiCanvasGroup`s.
    pub resolved_alpha: f32,
    /// `true` if solved by `taffy` flow inside a layout container; `false` if positioned by `RectTransform`.
    pub participated_in_flow: bool,
    /// Sub-pixel post-layout render transform preserved unrounded even under `pixel_perfect = true`.
    pub render_transform: UiRenderTransform,
    /// Effective visibility (`visible && ancestor_visible`).
    pub visible: bool,
}

/// Immutable per-frame solved layout snapshot for one [`UiCanvas`](ae_plugin_api::UiCanvas) tree.
#[derive(Debug, Clone, Default)]
pub struct SolvedCanvasLayout {
    /// Root canvas entity ID.
    pub canvas_entity: Option<Entity>,
    /// Effective logical viewport scale factor computed from `UiCanvas::scale_mode`.
    pub canvas_scale_factor: f32,
    /// Solved node map keyed by `entity.to_bits().get()`.
    nodes: BTreeMap<u64, SolvedNodeLayout>,
    /// Deterministic pre-order traversal list of solved entities.
    ordered_entities: Vec<Entity>,
}

impl SolvedCanvasLayout {
    /// Returns the solved layout for `entity`, if present in this canvas snapshot.
    #[must_use]
    pub fn get(&self, entity: Entity) -> Option<&SolvedNodeLayout> {
        self.nodes.get(&entity.to_bits().get())
    }

    /// Returns entities in deterministic pre-order traversal sequence.
    #[must_use]
    pub fn ordered_entities(&self) -> &[Entity] {
        &self.ordered_entities
    }

    /// Returns total solved node count in this canvas tree.
    #[must_use]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Returns `true` when zero nodes were solved.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub(crate) fn insert(&mut self, node: SolvedNodeLayout) {
        self.ordered_entities.push(node.entity);
        self.nodes.insert(node.entity.to_bits().get(), node);
    }
}

/// Shared read-only frame parameters supplied to [`UiLayoutSolver::solve_canvas`](super::UiLayoutSolver::solve_canvas).
pub struct UiLayoutSolveContext<'a> {
    /// Active viewport rectangle in logical pixels.
    pub viewport_rect: UiRect,
    /// OS safe-area insets (notches, gesture bars, virtual keyboard).
    pub safe_area: SafeAreaInsets,
    /// Physical DPI scale ratio (`pixels_per_point`, e.g. `1.0`, `1.25`, `2.0`).
    pub dpi_scale: f32,
    /// Platform/app default writing direction inherited by `UiLayoutDirection::Inherit`.
    pub default_direction: UiLayoutDirection,
    /// Injected CPU text measurer used by `taffy` intrinsic measure callbacks.
    pub text_measurer: &'a dyn UiTextMeasurer,
}
