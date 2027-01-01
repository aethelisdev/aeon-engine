// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Draw command stream for interleaved Z-ordered UI compositing and hardware scissor clipping.

use crate::external_texture_pipeline::ExternalTextureQuadInstance;
use crate::icon_pipeline::IconQuadInstance;
use crate::quad::QuadInstance;
use crate::texture_pipeline::TextureQuadInstance;
use irisui_core::node::{ExternalTextureComposite, ExternalTextureId};

/// Individual render command in an interleaved, Z-ordered UI draw list.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DrawCommand {
    /// Draw a range of instanced SDF quads.
    DrawSdfQuads {
        /// Start index in the instanced quad buffer.
        start: u32,
        /// Number of quads to draw in this batch.
        count: u32,
    },
    /// Draw a textured quad from the `Texture2DArray` atlas (e.g. thumbnails, mipmapped sheets).
    DrawTexture {
        /// Index of the texture instance in the texture quad buffer.
        instance_index: u32,
    },
    /// Draw a crisp physical-pixel-snapped UI icon from the `Texture2D` shelf atlas.
    DrawIcon {
        /// Index of the icon instance in the icon quad buffer.
        instance_index: u32,
    },
    /// Draw an externally owned 2D texture (e.g. 3D engine viewport render target).
    DrawExternalTexture {
        /// External texture identifier in the external texture table.
        id: ExternalTextureId,
        /// Index of the external texture instance in the external instance buffer.
        instance_index: u32,
    },
    /// Set hardware scissor clipping rectangle.
    SetScissor {
        /// X offset in physical pixels.
        x: u32,
        /// Y offset in physical pixels.
        y: u32,
        /// Width in physical pixels.
        width: u32,
        /// Height in physical pixels.
        height: u32,
    },
    /// Reset hardware scissor rectangle to full screen dimensions.
    ResetScissor,
}

/// Describes an allocated slice of instanced quads belonging to an invalidation boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BoundarySlice {
    /// Start index in the instanced quad buffer.
    pub start: u32,
    /// Number of instanced quads in this slice.
    pub count: u32,
}

/// Ordered list of draw commands and instanced batches for pixel-accurate Z-order compositing.
#[derive(Debug, Default)]
pub struct DrawCommandList {
    /// Sequential draw and scissor commands in exact front-to-back/back-to-front Z-order.
    pub commands: Vec<DrawCommand>,
    /// Flattened SDF quad instances.
    pub quads: Vec<QuadInstance>,
    /// Flattened texture quad instances (`Texture2DArray`).
    pub texture_quads: Vec<TextureQuadInstance>,
    /// Flattened crisp UI icon quad instances (`Texture2D` shelf atlas, physical pixels).
    pub icon_quads: Vec<IconQuadInstance>,
    /// Flattened external texture quad instances.
    pub external_texture_quads: Vec<ExternalTextureQuadInstance>,
    /// Slices of instanced quads mapped to invalidation boundaries for partial GPU uploads.
    pub boundary_slices: Vec<(irisui_core::WidgetId, BoundarySlice)>,
    /// Slices of atlas texture quads mapped to invalidation boundaries for in-place patching.
    pub texture_boundary_slices: Vec<(irisui_core::WidgetId, BoundarySlice)>,
    /// Slices of crisp icon quads mapped to invalidation boundaries for in-place patching.
    pub icon_boundary_slices: Vec<(irisui_core::WidgetId, BoundarySlice)>,
    /// Slices of external texture quads mapped to invalidation boundaries for in-place patching.
    pub external_boundary_slices: Vec<(irisui_core::WidgetId, BoundarySlice)>,
    /// Per-[`irisui_core::UiLayer`] command index ranges enabling interleaved quad/text passes.
    pub layer_command_ranges: [std::ops::Range<usize>; 6],
    /// `true` when at least one external texture command uses cutout compositing (e.g. viewport RTT).
    pub has_cutout_external_textures: bool,
    /// `true` when at least one external texture command uses straight-alpha Z-ordered compositing.
    pub has_alpha_over_external_textures: bool,
}

impl DrawCommandList {
    /// Creates a new, empty draw command list.
    pub fn new() -> Self {
        Self::default()
    }

    /// Clears all commands and instance buffers for reuse without reallocating heap capacity.
    pub fn clear(&mut self) {
        self.commands.clear();
        self.quads.clear();
        self.texture_quads.clear();
        self.icon_quads.clear();
        self.external_texture_quads.clear();
        self.boundary_slices.clear();
        self.texture_boundary_slices.clear();
        self.icon_boundary_slices.clear();
        self.external_boundary_slices.clear();
        self.layer_command_ranges = std::array::from_fn(|_| 0..0);
        self.has_cutout_external_textures = false;
        self.has_alpha_over_external_textures = false;
    }

    #[inline]
    fn record_boundary_slice(
        slices: &mut Vec<(irisui_core::WidgetId, BoundarySlice)>,
        index: u32,
        boundary: Option<irisui_core::WidgetId>,
    ) {
        let Some(b_id) = boundary else {
            return;
        };
        if let Some((last_id, last_slice)) = slices.last_mut()
            && *last_id == b_id
            && last_slice.start + last_slice.count == index
        {
            last_slice.count += 1;
        } else {
            slices.push((
                b_id,
                BoundarySlice {
                    start: index,
                    count: 1,
                },
            ));
        }
    }

    #[inline]
    fn rebase_slices_drain(
        dst: &mut Vec<(irisui_core::WidgetId, BoundarySlice)>,
        src: &mut Vec<(irisui_core::WidgetId, BoundarySlice)>,
        offset: u32,
    ) {
        for (id, slice) in src.drain(..) {
            if let Some((last_id, last_slice)) = dst.last_mut()
                && *last_id == id
                && last_slice.start + last_slice.count == slice.start + offset
            {
                last_slice.count += slice.count;
            } else {
                dst.push((
                    id,
                    BoundarySlice {
                        start: slice.start + offset,
                        count: slice.count,
                    },
                ));
            }
        }
    }

    /// Appends an SDF quad to the active batch or begins a new batch.
    #[inline]
    pub fn push_quad(&mut self, quad: QuadInstance) {
        self.push_quad_with_boundary(quad, None);
    }

    /// Appends an SDF quad to the active batch, attributing ownership to a boundary.
    ///
    /// If the previous slice belongs to the same boundary and is contiguous, it is extended
    /// without additional heap allocation.
    pub fn push_quad_with_boundary(
        &mut self,
        quad: QuadInstance,
        boundary: Option<irisui_core::WidgetId>,
    ) {
        let current_len = self.quads.len() as u32;
        self.quads.push(quad);

        if let Some(DrawCommand::DrawSdfQuads { count, .. }) = self.commands.last_mut() {
            *count += 1;
        } else {
            self.commands.push(DrawCommand::DrawSdfQuads {
                start: current_len,
                count: 1,
            });
        }

        Self::record_boundary_slice(&mut self.boundary_slices, current_len, boundary);
    }

    /// Appends a textured quad drawing command.
    pub fn push_texture_quad(&mut self, tex_quad: TextureQuadInstance) {
        self.push_texture_quad_with_boundary(tex_quad, None);
    }

    /// Appends a textured quad drawing command attributed to an invalidation boundary.
    pub fn push_texture_quad_with_boundary(
        &mut self,
        tex_quad: TextureQuadInstance,
        boundary: Option<irisui_core::WidgetId>,
    ) {
        let instance_index = self.texture_quads.len() as u32;
        self.texture_quads.push(tex_quad);
        self.commands
            .push(DrawCommand::DrawTexture { instance_index });
        Self::record_boundary_slice(&mut self.texture_boundary_slices, instance_index, boundary);
    }

    /// Appends a crisp physical-pixel-snapped UI icon draw command (`Texture2D` shelf atlas).
    pub fn push_icon_quad(&mut self, icon_quad: IconQuadInstance) {
        self.push_icon_quad_with_boundary(icon_quad, None);
    }

    /// Appends a crisp UI icon draw command attributed to an invalidation boundary.
    pub fn push_icon_quad_with_boundary(
        &mut self,
        icon_quad: IconQuadInstance,
        boundary: Option<irisui_core::WidgetId>,
    ) {
        let instance_index = self.icon_quads.len() as u32;
        self.icon_quads.push(icon_quad);
        self.commands.push(DrawCommand::DrawIcon { instance_index });
        Self::record_boundary_slice(&mut self.icon_boundary_slices, instance_index, boundary);
    }

    /// Appends an external texture quad drawing command.
    pub fn push_external_texture_quad(
        &mut self,
        id: ExternalTextureId,
        quad: ExternalTextureQuadInstance,
    ) {
        self.push_external_texture_quad_with_boundary(id, quad, None);
    }

    /// Appends an external texture quad drawing command attributed to an invalidation boundary.
    pub fn push_external_texture_quad_with_boundary(
        &mut self,
        id: ExternalTextureId,
        quad: ExternalTextureQuadInstance,
        boundary: Option<irisui_core::WidgetId>,
    ) {
        self.push_external_texture_quad_with_mode(
            id,
            quad,
            boundary,
            ExternalTextureComposite::Cutout,
        );
    }

    /// Appends an external texture quad drawing command with an explicit compositing mode.
    pub fn push_external_texture_quad_with_mode(
        &mut self,
        id: ExternalTextureId,
        quad: ExternalTextureQuadInstance,
        boundary: Option<irisui_core::WidgetId>,
        composite: ExternalTextureComposite,
    ) {
        let instance_index = self.external_texture_quads.len() as u32;
        self.external_texture_quads.push(quad);
        self.commands
            .push(DrawCommand::DrawExternalTexture { id, instance_index });
        match composite {
            ExternalTextureComposite::Cutout => self.has_cutout_external_textures = true,
            ExternalTextureComposite::AlphaOver => self.has_alpha_over_external_textures = true,
        }
        Self::record_boundary_slice(&mut self.external_boundary_slices, instance_index, boundary);
    }

    /// Sets the active hardware scissor rectangle for subsequent draw calls.
    pub fn push_scissor(&mut self, x: u32, y: u32, width: u32, height: u32) {
        self.commands.push(DrawCommand::SetScissor {
            x,
            y,
            width,
            height,
        });
    }

    /// Resets the hardware scissor rectangle to full screen dimensions.
    #[inline]
    pub fn push_reset_scissor(&mut self) {
        self.commands.push(DrawCommand::ResetScissor);
    }

    /// Returns `true` if this command list contains no draw commands or instances.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
            && self.quads.is_empty()
            && self.texture_quads.is_empty()
            && self.icon_quads.is_empty()
            && self.external_texture_quads.is_empty()
    }

    /// Merges another `DrawCommandList` onto the end of this list, rebasing batch indices.
    ///
    /// Preserves exact Z-ordering while shifting batch start indices and texture instance pointers
    /// to maintain consistency with the appended buffers.
    pub fn append(&mut self, mut other: DrawCommandList) {
        self.append_drain(&mut other);
    }

    /// Moves all commands and instances from `other` into `self` while preserving `other`'s
    /// allocated vector heap capacities for scratch reuse.
    pub fn append_drain(&mut self, other: &mut DrawCommandList) {
        let quad_offset = self.quads.len() as u32;
        let tex_offset = self.texture_quads.len() as u32;
        let icon_offset = self.icon_quads.len() as u32;
        let ext_offset = self.external_texture_quads.len() as u32;

        self.quads.append(&mut other.quads);
        self.texture_quads.append(&mut other.texture_quads);
        self.icon_quads.append(&mut other.icon_quads);
        self.external_texture_quads
            .append(&mut other.external_texture_quads);
        self.has_cutout_external_textures |= other.has_cutout_external_textures;
        self.has_alpha_over_external_textures |= other.has_alpha_over_external_textures;

        Self::rebase_slices_drain(
            &mut self.boundary_slices,
            &mut other.boundary_slices,
            quad_offset,
        );
        Self::rebase_slices_drain(
            &mut self.texture_boundary_slices,
            &mut other.texture_boundary_slices,
            tex_offset,
        );
        Self::rebase_slices_drain(
            &mut self.icon_boundary_slices,
            &mut other.icon_boundary_slices,
            icon_offset,
        );
        Self::rebase_slices_drain(
            &mut self.external_boundary_slices,
            &mut other.external_boundary_slices,
            ext_offset,
        );

        for mut cmd in other.commands.drain(..) {
            match &mut cmd {
                DrawCommand::DrawSdfQuads { start, .. } => *start += quad_offset,
                DrawCommand::DrawTexture { instance_index } => *instance_index += tex_offset,
                DrawCommand::DrawIcon { instance_index } => *instance_index += icon_offset,
                DrawCommand::DrawExternalTexture { instance_index, .. } => {
                    *instance_index += ext_offset
                }
                DrawCommand::SetScissor { .. } | DrawCommand::ResetScissor => {}
            }
            self.commands.push(cmd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_draw_command_list_append_rebases_indices() {
        let mut list_a = DrawCommandList::new();
        list_a.push_quad(QuadInstance::default());
        list_a.push_quad(QuadInstance::default());
        assert_eq!(list_a.quads.len(), 2);
        assert_eq!(
            list_a.commands,
            vec![DrawCommand::DrawSdfQuads { start: 0, count: 2 }]
        );

        let mut list_b = DrawCommandList::new();
        list_b.push_quad(QuadInstance::default());
        assert_eq!(list_b.quads.len(), 1);
        assert_eq!(
            list_b.commands,
            vec![DrawCommand::DrawSdfQuads { start: 0, count: 1 }]
        );

        list_a.append(list_b);
        assert_eq!(list_a.quads.len(), 3);
        assert_eq!(list_a.commands.len(), 2);
        assert_eq!(
            list_a.commands[0],
            DrawCommand::DrawSdfQuads { start: 0, count: 2 }
        );
        assert_eq!(
            list_a.commands[1],
            DrawCommand::DrawSdfQuads { start: 2, count: 1 }
        );
    }

    #[test]
    fn test_append_drain_preserves_scratch_capacity_and_boundary_slices() {
        let mut tree = irisui_core::tree::UiTree::new();
        let b1 = tree.create_node();
        let b2 = tree.create_node();

        let mut scratch = DrawCommandList::new();
        scratch.quads.reserve(16);
        let initial_cap = scratch.quads.capacity();
        scratch.push_quad_with_boundary(QuadInstance::default(), Some(b1));
        scratch.push_texture_quad_with_boundary(
            TextureQuadInstance::new([0.0; 4], [0.0; 4], 0, [1.0; 4], [0.0; 4]),
            Some(b2),
        );

        let mut output = DrawCommandList::new();
        output.push_quad_with_boundary(QuadInstance::default(), Some(b1));
        output.append_drain(&mut scratch);

        assert!(scratch.is_empty());
        assert!(scratch.quads.capacity() >= initial_cap);
        assert_eq!(output.quads.len(), 2);
        assert_eq!(output.texture_quads.len(), 1);
        assert_eq!(output.boundary_slices.len(), 1);
        assert_eq!(output.boundary_slices[0].1.count, 2);
        assert_eq!(output.texture_boundary_slices.len(), 1);
        assert_eq!(output.texture_boundary_slices[0].0, b2);
    }
}
