// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.
use super::state::RenderState;

impl RenderState {
    /// Evaluates blend-shape `morph_weights` and linear-blend `palette` matrices directly on the
    /// GPU via [`ae_pbr::MorphSkinPipeline`], falling back to CPU skinning when GPU deformation
    /// buffers are absent.
    pub fn update_model_deformation(
        &self,
        assets: &mut crate::asset::AssetManager,
        handle: crate::asset::AssetHandle,
        palette: Option<&ae_animation::SkinningPalette>,
        morph_weights: &[f32],
    ) {
        let Some(model) = assets.models.get_mut(handle) else {
            return;
        };
        if let Some(ref r3d) = self.r3d
            && let Some(ref gpu) = model.gpu_deform
        {
            let active_morphs = morph_weights.len().min(gpu.max_morphs) as u32;
            if active_morphs > 0 {
                self.queue.write_buffer(
                    &gpu.morph_weights_buffer,
                    0,
                    bytemuck::cast_slice(&morph_weights[..active_morphs as usize]),
                );
            }
            let (apply_skinning, joint_count) = if let Some(pal) = palette
                && !pal.is_empty()
            {
                let jc = pal.matrices.len().min(gpu.max_joints);
                self.queue.write_buffer(
                    &gpu.joint_matrices_buffer,
                    0,
                    bytemuck::cast_slice(&pal.matrices[..jc]),
                );
                (1u32, jc as u32)
            } else {
                (0u32, 0u32)
            };

            let params = ae_pbr::MorphSkinParamsUniform {
                vertex_count: gpu.vertex_count,
                morph_count: active_morphs,
                joint_count,
                apply_skinning,
            };
            self.queue
                .write_buffer(&gpu.params_buffer, 0, bytemuck::bytes_of(&params));

            let mut encoder = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("Morph & Skin Compute Encoder"),
                });
            r3d.pipelines
                .morph_skin
                .dispatch(&mut encoder, &gpu.bind_group, gpu.vertex_count);
            self.queue.submit(std::iter::once(encoder.finish()));
            return;
        }

        if let Some(pal) = palette
            && !pal.is_empty()
            && !model.raw_skin_vertices.is_empty()
        {
            ae_mesh::apply_skinning_palette(&model.raw_skin_vertices, pal, &mut model.gpu_vertices);
            self.queue.write_buffer(
                &model.vertex_buffer,
                0,
                bytemuck::cast_slice(&model.gpu_vertices),
            );
        }
    }

    /// Evaluates vertex skinning transforms and updates the WGPU vertex buffer in real-time.
    ///
    /// For each vertex, calculates `position = sum(skin_matrix_i * weight_i * bind_position)`.
    pub fn update_model_skinning(
        &self,
        assets: &mut crate::asset::AssetManager,
        handle: crate::asset::AssetHandle,
        palette: &ae_animation::SkinningPalette,
    ) {
        self.update_model_deformation(assets, handle, Some(palette), &[]);
    }
}
