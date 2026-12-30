// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Cached multi-map GPU PBR material bind groups (`@group(3)`) and 1x1 neutral fallbacks.
//!
//! Resolves per-submesh glTF channels and optional ECS [`ae_plugin_api::PbrMaterial`] overrides
//! into deduplicated `(wgpu::Buffer, wgpu::BindGroup)` entries without per-frame allocations on cache hits.

use crate::asset::{AssetHandle, AssetStorage};
use crate::render::types::{ModelAsset, TextureAsset};
use ae_mesh::ModelSubmesh;
use ae_pbr::{PbrMaterialUniform, material_texture_mask};
use ae_plugin_api::PbrMaterial;
use ae_texture::{ColorSpace, CpuTextureData, FallbackTextureGenerator};
use std::collections::HashMap;
use wgpu::util::DeviceExt;

/// Total number of material texture channels bound in `@group(3)` (`t_albedo ..= t_detail_normal`).
pub const PBR_MATERIAL_TEXTURE_SLOTS: usize = 7;

/// Neutral 1x1 GPU fallback textures and default anisotropic sampler used for unassigned
/// `@group(3)` PBR material texture bindings.
pub struct PbrFallbackTextures {
    /// White 1x1 sRGB fallback (`[255, 255, 255, 255]`) for albedo and detail albedo.
    pub white_albedo: wgpu::TextureView,
    /// Flat 1x1 linear tangent normal (`[128, 128, 255, 255]`) representing `(0, 0, 1)`.
    pub flat_normal: wgpu::TextureView,
    /// Default 1x1 linear metallic-roughness (`[0, 255, 0, 255]`).
    pub metallic_roughness: wgpu::TextureView,
    /// Default 1x1 linear unoccluded ambient occlusion (`[255, 255, 255, 255]`).
    pub ao: wgpu::TextureView,
    /// Default 1x1 black sRGB emissive fallback (`[0, 0, 0, 255]`).
    pub emissive: wgpu::TextureView,
    /// Default repeating anisotropic sampler shared when no explicit albedo texture sampler exists.
    pub default_sampler: wgpu::Sampler,
}

impl PbrFallbackTextures {
    /// Creates all 1x1 GPU fallback textures and the default material sampler on `device`.
    #[must_use]
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let white_albedo = upload_fallback_view(
            device,
            queue,
            "PBR Fallback Albedo",
            &FallbackTextureGenerator::white_1x1(),
        );
        let flat_normal = upload_fallback_view(
            device,
            queue,
            "PBR Fallback Normal",
            &FallbackTextureGenerator::flat_normal_1x1(),
        );
        let metallic_roughness = upload_fallback_view(
            device,
            queue,
            "PBR Fallback MetallicRoughness",
            &FallbackTextureGenerator::default_metallic_roughness_1x1(),
        );
        let ao = upload_fallback_view(
            device,
            queue,
            "PBR Fallback AO",
            &FallbackTextureGenerator::default_ao_1x1(),
        );
        let emissive = upload_fallback_view(
            device,
            queue,
            "PBR Fallback Emissive",
            &FallbackTextureGenerator::black_emissive_1x1(),
        );
        let default_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("PBR Default Material Sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 16,
            ..Default::default()
        });
        Self {
            white_albedo,
            flat_normal,
            metallic_roughness,
            ao,
            emissive,
            default_sampler,
        }
    }
}

fn upload_fallback_view(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    cpu: &CpuTextureData,
) -> wgpu::TextureView {
    let format = match cpu.color_space {
        ColorSpace::Srgb => wgpu::TextureFormat::Rgba8UnormSrgb,
        ColorSpace::Linear => wgpu::TextureFormat::Rgba8Unorm,
    };
    let tex = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: cpu.width.max(1),
                height: cpu.height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &cpu.bytes,
    );
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

/// Deterministic stack-only lookup key uniquely identifying a `@group(3)` PBR material bind group.
///
/// Canonicalizes signed zero float bits (`-0.0 -> +0.0`) and couples texture handles with each
/// asset's live hot-reload revision so GPU bind groups never go stale after reloads.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct MaterialCacheKey {
    /// Canonicalized raw 32-bit representation of [`PbrMaterialUniform`] (`28 x u32`).
    pub uniform_words: [u32; 28],
    /// Resolved live `(AssetHandle, revision)` per PBR texture slot (`0..=6`).
    pub texture_slots: [Option<(AssetHandle, u64)>; PBR_MATERIAL_TEXTURE_SLOTS],
}

impl MaterialCacheKey {
    /// Constructs a canonical lookup key from `uniform`, `slots`, and resident `textures`.
    ///
    /// Dangling or missing handles degrade cleanly to `None` so fallback views match consistently.
    #[must_use]
    pub fn from_spec(
        uniform: &PbrMaterialUniform,
        slots: &[Option<AssetHandle>; PBR_MATERIAL_TEXTURE_SLOTS],
        textures: &AssetStorage<TextureAsset>,
    ) -> Self {
        let raw_words: [u32; 28] = bytemuck::cast(*uniform);
        let mut uniform_words = raw_words;
        // Canonicalize IEEE-754 negative zero across all float vec4 words (`0..24`), leaving integer flags intact.
        for word in &mut uniform_words[..24] {
            if (*word & 0x7fff_ffff) == 0 {
                *word = 0;
            }
        }
        let texture_slots = std::array::from_fn(|idx| {
            slots[idx].and_then(|handle| textures.get(handle).map(|tex| (handle, tex.revision)))
        });
        Self {
            uniform_words,
            texture_slots,
        }
    }
}

struct CachedPbrMaterial {
    _uniform_buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

/// Persistent GPU cache deduplicating `@group(3)` [`PbrMaterialUniform`] buffers and bind groups.
///
/// ID `0` always identifies the built-in default white dielectric material bind group created at startup.
pub struct PbrMaterialCache {
    fallbacks: PbrFallbackTextures,
    default_entry: CachedPbrMaterial,
    entries: Vec<CachedPbrMaterial>,
    lookup: HashMap<MaterialCacheKey, u64>,
}

impl PbrMaterialCache {
    /// Initializes fallback textures and pre-allocates the default PBR material (`id = 0`).
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        material_bgl: &wgpu::BindGroupLayout,
    ) -> Self {
        let fallbacks = PbrFallbackTextures::new(device, queue);
        let default_uniform = PbrMaterialUniform::default();
        let default_slots = [None; PBR_MATERIAL_TEXTURE_SLOTS];
        let default_entry = create_cached_material_entry(
            device,
            material_bgl,
            &fallbacks,
            &default_uniform,
            &default_slots,
            None,
        );
        Self {
            fallbacks,
            default_entry,
            entries: Vec::new(),
            lookup: HashMap::new(),
        }
    }

    /// Resolves `spec` to a cached `@group(3)` ID, creating the GPU uniform buffer and bind group
    /// only on cache miss. Subsequent frames incur zero heap or GPU allocations.
    pub fn resolve_or_insert(
        &mut self,
        device: &wgpu::Device,
        material_bgl: &wgpu::BindGroupLayout,
        textures: &AssetStorage<TextureAsset>,
        uniform: &PbrMaterialUniform,
        slots: &[Option<AssetHandle>; PBR_MATERIAL_TEXTURE_SLOTS],
    ) -> u64 {
        let key = MaterialCacheKey::from_spec(uniform, slots, textures);
        if let Some(&id) = self.lookup.get(&key) {
            return id;
        }
        if *uniform == PbrMaterialUniform::default()
            && key.texture_slots.iter().all(Option::is_none)
        {
            return 0;
        }

        let entry = create_cached_material_entry(
            device,
            material_bgl,
            &self.fallbacks,
            uniform,
            slots,
            Some(textures),
        );
        self.entries.push(entry);
        let id = self.entries.len() as u64;
        self.lookup.insert(key, id);
        id
    }

    /// Looks up a previously prepared material ID in $O(1)$ without mutating or allocating.
    ///
    /// Falls back cleanly to ID `0` (default white dielectric) if a material was not pre-warmed.
    #[inline]
    #[must_use]
    pub fn resolve_id(
        &self,
        uniform: &PbrMaterialUniform,
        slots: &[Option<AssetHandle>; PBR_MATERIAL_TEXTURE_SLOTS],
        textures: &AssetStorage<TextureAsset>,
    ) -> u64 {
        let key = MaterialCacheKey::from_spec(uniform, slots, textures);
        self.lookup.get(&key).copied().unwrap_or(0)
    }

    /// Returns the `@group(3)` WGPU bind group associated with `id`.
    #[inline]
    #[must_use]
    pub fn bind_group(&self, id: u64) -> &wgpu::BindGroup {
        if id == 0 {
            return &self.default_entry.bind_group;
        }
        self.entries
            .get((id - 1) as usize)
            .map_or(&self.default_entry.bind_group, |e| &e.bind_group)
    }

    /// Returns the default white dielectric `@group(3)` bind group (`id = 0`).
    #[inline]
    #[must_use]
    pub fn default_bind_group(&self) -> &wgpu::BindGroup {
        &self.default_entry.bind_group
    }

    /// Returns the shared 1x1 neutral fallback textures and default sampler reused by
    /// line ribbons and other subsystems so fallback VRAM textures are never duplicated.
    #[inline]
    #[must_use]
    pub fn fallbacks(&self) -> &PbrFallbackTextures {
        &self.fallbacks
    }
}

fn resolve_slot_view<'a>(
    textures: Option<&'a AssetStorage<TextureAsset>>,
    slots: &[Option<AssetHandle>; PBR_MATERIAL_TEXTURE_SLOTS],
    slot_idx: usize,
    fallback: &'a wgpu::TextureView,
) -> &'a wgpu::TextureView {
    if let Some(store) = textures
        && let Some(h) = slots[slot_idx]
        && let Some(tex) = store.get(h)
    {
        return &tex.view;
    }
    fallback
}

fn create_cached_material_entry(
    device: &wgpu::Device,
    material_bgl: &wgpu::BindGroupLayout,
    fallbacks: &PbrFallbackTextures,
    uniform: &PbrMaterialUniform,
    slots: &[Option<AssetHandle>; PBR_MATERIAL_TEXTURE_SLOTS],
    textures: Option<&AssetStorage<TextureAsset>>,
) -> CachedPbrMaterial {
    let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("PBR Material Uniform Buffer"),
        contents: bytemuck::bytes_of(uniform),
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    });

    let sampler = textures
        .and_then(|store| {
            slots
                .iter()
                .flatten()
                .find_map(|h| store.get(*h).map(|t| &t.sampler))
        })
        .unwrap_or(&fallbacks.default_sampler);

    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("PBR Material BindGroup"),
        layout: material_bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(resolve_slot_view(
                    textures,
                    slots,
                    0,
                    &fallbacks.white_albedo,
                )),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(resolve_slot_view(
                    textures,
                    slots,
                    1,
                    &fallbacks.flat_normal,
                )),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(resolve_slot_view(
                    textures,
                    slots,
                    2,
                    &fallbacks.metallic_roughness,
                )),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::TextureView(resolve_slot_view(
                    textures,
                    slots,
                    3,
                    &fallbacks.ao,
                )),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::TextureView(resolve_slot_view(
                    textures,
                    slots,
                    4,
                    &fallbacks.emissive,
                )),
            },
            wgpu::BindGroupEntry {
                binding: 6,
                resource: wgpu::BindingResource::TextureView(resolve_slot_view(
                    textures,
                    slots,
                    5,
                    &fallbacks.white_albedo,
                )),
            },
            wgpu::BindGroupEntry {
                binding: 7,
                resource: wgpu::BindingResource::TextureView(resolve_slot_view(
                    textures,
                    slots,
                    6,
                    &fallbacks.flat_normal,
                )),
            },
            wgpu::BindGroupEntry {
                binding: 8,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    });

    CachedPbrMaterial {
        _uniform_buffer: uniform_buffer,
        bind_group,
    }
}

/// Slice-level albedo resolver shared by [`resolve_submesh_albedo_handle`] and unit tests.
///
/// Returns `None` (1x1 white fallback) when the submesh has no `baseColorTexture` and the
/// override equals the model's auto-assigned `default_texture`, so untextured glass/lamp
/// materials never inherit an unrelated first embedded image.
fn resolve_submesh_albedo_slices(
    embedded_textures: &[AssetHandle],
    default_texture: Option<AssetHandle>,
    submesh: &ModelSubmesh,
    override_tex: Option<AssetHandle>,
    textures: &AssetStorage<TextureAsset>,
) -> Option<AssetHandle> {
    match override_tex {
        Some(custom_tex) if Some(custom_tex) != default_texture => {
            if let Some(tex_idx) = submesh.texture_index
                && tex_idx > 0
                && embedded_textures.len() > 1
            {
                embedded_textures
                    .get(tex_idx)
                    .copied()
                    .filter(|h| textures.get(*h).is_some())
                    .or(Some(custom_tex))
            } else {
                Some(custom_tex)
            }
        }
        _ => submesh
            .texture_index
            .and_then(|idx| embedded_textures.get(idx).copied())
            .filter(|h| textures.get(*h).is_some()),
    }
}

/// Resolves the effective albedo [`AssetHandle`] for a `ModelSubmesh` honoring entity texture overrides.
///
/// An explicit user override distinct from `model.default_texture` wins (except when a
/// multi-texture model's submesh references its own non-zero embedded slot). Otherwise only
/// the submesh's own `texture_index` is used; missing/unloaded slots return `None`.
#[must_use]
pub fn resolve_submesh_albedo_handle(
    model: &ModelAsset,
    submesh: &ModelSubmesh,
    override_tex: Option<AssetHandle>,
    textures: &AssetStorage<TextureAsset>,
) -> Option<AssetHandle> {
    resolve_submesh_albedo_slices(
        &model.embedded_textures,
        model.default_texture,
        submesh,
        override_tex,
        textures,
    )
}

#[inline]
fn resolve_model_slot(
    model: &ModelAsset,
    slot_idx: Option<usize>,
    textures: &AssetStorage<TextureAsset>,
) -> Option<AssetHandle> {
    slot_idx
        .and_then(|idx| model.embedded_textures.get(idx).copied())
        .filter(|h| textures.get(*h).is_some())
}

/// Resolves the complete GPU uniform and 7-channel texture slot array for a primitive or model submesh,
/// layering optional ECS [`PbrMaterial`] overrides cleanly on top of glTF submesh defaults.
#[must_use]
pub fn resolve_surface_material_spec(
    model: Option<&ModelAsset>,
    submesh: Option<&ModelSubmesh>,
    override_tex: Option<AssetHandle>,
    mat_override: Option<&PbrMaterial>,
    textures: &AssetStorage<TextureAsset>,
) -> (
    PbrMaterialUniform,
    [Option<AssetHandle>; PBR_MATERIAL_TEXTURE_SLOTS],
) {
    let sub_albedo = match (model, submesh) {
        (Some(m), Some(s)) => resolve_submesh_albedo_handle(m, s, override_tex, textures),
        (Some(m), None) => override_tex.or(m.default_texture),
        _ => override_tex,
    };
    let sub_normal = model
        .zip(submesh)
        .and_then(|(m, s)| resolve_model_slot(m, s.normal_texture_index, textures));
    let sub_mr = model
        .zip(submesh)
        .and_then(|(m, s)| resolve_model_slot(m, s.metallic_roughness_texture_index, textures));
    let sub_ao = model
        .zip(submesh)
        .and_then(|(m, s)| resolve_model_slot(m, s.occlusion_texture_index, textures));
    let sub_emissive = model
        .zip(submesh)
        .and_then(|(m, s)| resolve_model_slot(m, s.emissive_texture_index, textures));

    let base_slots = [
        sub_albedo,
        sub_normal,
        sub_mr,
        sub_ao,
        sub_emissive,
        None,
        None,
    ];
    let mut retained_uv1_mask = submesh.map_or(0, |s| s.uv1_mask);
    let resolved_slots: [Option<AssetHandle>; PBR_MATERIAL_TEXTURE_SLOTS] = match mat_override {
        Some(ov) => {
            let ov_slots = ov.texture_slots();
            std::array::from_fn(|idx| {
                let valid_ov = ov_slots[idx].filter(|h| textures.get(*h).is_some());
                if valid_ov.is_some() && idx < 5 {
                    retained_uv1_mask &= !(1u32 << idx);
                }
                valid_ov.or(base_slots[idx])
            })
        }
        None => base_slots,
    };

    let mut mask = 0u32;
    let slot_bits = [
        material_texture_mask::ALBEDO,
        material_texture_mask::NORMAL,
        material_texture_mask::METALLIC_ROUGHNESS,
        material_texture_mask::AO,
        material_texture_mask::EMISSIVE,
        material_texture_mask::DETAIL_ALBEDO,
        material_texture_mask::DETAIL_NORMAL,
    ];
    for (idx, bit) in slot_bits.iter().enumerate() {
        if let Some(h) = resolved_slots[idx]
            && textures.get(h).is_some()
        {
            mask |= *bit;
        }
    }

    let uniform = match (mat_override, submesh) {
        (Some(ov), Some(sub)) => {
            PbrMaterialUniform::from_component_on_submesh(ov, sub, mask, retained_uv1_mask)
        }
        (Some(ov), None) => PbrMaterialUniform::from_component(ov, mask),
        (None, Some(sub)) => PbrMaterialUniform::from_submesh(sub, mask),
        (None, None) => PbrMaterialUniform {
            flags: [0, mask, 0, 0],
            ..PbrMaterialUniform::default()
        },
    };

    (uniform, resolved_slots)
}

impl crate::render::engine::Render3DState {
    /// Pre-warms cached `@group(3)` PBR material buffers and bind groups for all active primitive
    /// and model submesh batches before recording the forward pass.
    pub(crate) fn prepare_frame_materials(
        &mut self,
        device: &wgpu::Device,
        scene: &crate::render::RenderScene,
        asset_manager: &crate::asset::AssetManager,
        use_indirect_fallback: bool,
    ) {
        let resolve_ov = |material_id: u32| -> Option<&PbrMaterial> {
            material_id
                .checked_sub(1)
                .and_then(|idx| scene.material_overrides.get(idx as usize))
        };
        let warm_surface = |cache: &mut PbrMaterialCache,
                            model: Option<&ModelAsset>,
                            submesh: Option<&ModelSubmesh>,
                            override_tex: Option<AssetHandle>,
                            mat_override: Option<&PbrMaterial>| {
            let (uniform, slots) = resolve_surface_material_spec(
                model,
                submesh,
                override_tex,
                mat_override,
                &asset_manager.textures,
            );
            cache.resolve_or_insert(
                device,
                &self.uniforms.material_bind_group_layout,
                &asset_manager.textures,
                &uniform,
                &slots,
            );
        };

        let primitive_lists: [&[ae_pbr::RenderInstanceItem]; 6] = if use_indirect_fallback {
            [
                &self.frame_scratch.fallback_primitives[0],
                &self.frame_scratch.fallback_primitives[1],
                &self.frame_scratch.fallback_primitives[2],
                &self.frame_scratch.fallback_primitives[3],
                &self.frame_scratch.fallback_primitives[4],
                &self.frame_scratch.fallback_primitives[5],
            ]
        } else {
            [
                &scene.triangle_instances,
                &scene.cube_instances,
                &scene.sphere_instances,
                &scene.cylinder_instances,
                &scene.capsule_instances,
                &scene.torus_instances,
            ]
        };
        for list in primitive_lists {
            let mut cur = 0;
            while cur < list.len() {
                let tex = list[cur].texture;
                let mat_id = list[cur].material_id;
                while cur < list.len()
                    && list[cur].texture == tex
                    && list[cur].material_id == mat_id
                {
                    cur += 1;
                }
                warm_surface(
                    &mut self.material_cache,
                    None,
                    None,
                    tex,
                    resolve_ov(mat_id),
                );
            }
        }

        for batch in &self.frame_scratch.model_batches {
            if batch.instance_count == 0 {
                continue;
            }
            let Some(model) = asset_manager.models.get(batch.handle) else {
                continue;
            };
            let instances = &self.frame_scratch.model_instances
                [batch.instance_start..batch.instance_start + batch.instance_count];
            let mut cur = 0;
            while cur < instances.len() {
                let override_tex = instances[cur].texture;
                let mat_id = instances[cur].material_id;
                while cur < instances.len()
                    && instances[cur].texture == override_tex
                    && instances[cur].material_id == mat_id
                {
                    cur += 1;
                }
                let mat_override = resolve_ov(mat_id);
                if model.submeshes.is_empty() {
                    warm_surface(
                        &mut self.material_cache,
                        Some(model),
                        None,
                        override_tex,
                        mat_override,
                    );
                } else {
                    for submesh in &model.submeshes {
                        warm_surface(
                            &mut self.material_cache,
                            Some(model),
                            Some(submesh),
                            override_tex,
                            mat_override,
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_material_cache_key_canonicalizes_negative_zero_and_distinguishes_masks() {
        let empty_textures = AssetStorage::<TextureAsset>::default();
        let pos_zero = PbrMaterialUniform {
            uv_tiling_offset: [1.0, 1.0, 0.0, 0.0],
            ..PbrMaterialUniform::default()
        };
        let neg_zero = PbrMaterialUniform {
            uv_tiling_offset: [1.0, 1.0, -0.0, -0.0],
            ..PbrMaterialUniform::default()
        };
        let slots = [None; PBR_MATERIAL_TEXTURE_SLOTS];

        let k1 = MaterialCacheKey::from_spec(&pos_zero, &slots, &empty_textures);
        let k2 = MaterialCacheKey::from_spec(&neg_zero, &slots, &empty_textures);
        assert_eq!(k1, k2);

        let masked = PbrMaterialUniform {
            flags: [0, material_texture_mask::ALBEDO, 0, 0],
            ..PbrMaterialUniform::default()
        };
        let k3 = MaterialCacheKey::from_spec(&masked, &slots, &empty_textures);
        assert_ne!(k1, k3);
    }

    #[test]
    fn test_resolve_surface_material_spec_layers_and_overrides_submesh() {
        let empty_textures = AssetStorage::<TextureAsset>::default();
        let submesh = ModelSubmesh {
            base_color: [0.8, 0.4, 0.2, 1.0],
            metallic_factor: 0.75,
            roughness_factor: 0.35,
            emissive_factor: [1.0, 0.8, 0.2],
            alpha_cutoff: 0.45,
            double_sided: true,
            uv1_mask: material_texture_mask::METALLIC_ROUGHNESS | material_texture_mask::EMISSIVE,
            ..ModelSubmesh::default()
        };

        let (layered, _) = resolve_surface_material_spec(
            None,
            Some(&submesh),
            None,
            Some(&PbrMaterial::default()),
            &empty_textures,
        );
        assert_eq!(layered.base_color_factor, [0.8, 0.4, 0.2, 1.0]);
        assert_eq!(layered.emissive_factor_intensity, [1.0, 0.8, 0.2, 1.0]);
        assert_eq!(layered.pbr_params[0], 0.75);
        assert_eq!(layered.flags[2], 1);
        assert_eq!(layered.flags[3], submesh.uv1_mask);

        // Explicit override_submesh_pbr replaces scalars and clamps NaN while keeping topology flags.
        let override_mat = PbrMaterial {
            base_color: [0.1, f32::NAN, 0.9, 1.0],
            metallic: 2.0,
            roughness: 0.0,
            override_submesh_pbr: true,
            ..PbrMaterial::default()
        };
        let (ov_uniform, ov_slots) = resolve_surface_material_spec(
            None,
            Some(&submesh),
            Some(AssetHandle::default()),
            Some(&override_mat),
            &empty_textures,
        );
        assert_eq!(ov_uniform.base_color_factor, [0.1, 1.0, 0.9, 1.0]);
        assert_eq!(ov_uniform.pbr_params[0], 1.0);
        assert_eq!(ov_uniform.pbr_params[1], 0.04);
        assert_eq!(ov_uniform.flags[1], 0);
        assert_eq!(ov_uniform.flags[2], 1);
        assert_eq!(ov_uniform.flags[3], submesh.uv1_mask);
        assert!(ov_slots[0].is_some());
    }

    #[test]
    fn test_resolve_submesh_albedo_handle_does_not_leak_default_texture_when_untextured() {
        let store = AssetStorage::<TextureAsset>::default();
        let h = AssetHandle::default();
        let sub = |idx: Option<usize>| ModelSubmesh {
            texture_index: idx,
            ..ModelSubmesh::default()
        };
        let resolve = |emb: &[AssetHandle], def, s: &ModelSubmesh, ov| {
            resolve_submesh_albedo_slices(emb, def, s, ov, &store)
        };

        // Untextured submesh must never inherit the auto-assigned default texture.
        assert_eq!(resolve(&[h], Some(h), &sub(None), None), None);
        assert_eq!(resolve(&[h], Some(h), &sub(None), Some(h)), None);
        // Out-of-bounds / unloaded slot index returns white fallback instead of panicking.
        assert_eq!(resolve(&[h], Some(h), &sub(Some(99)), Some(h)), None);
        // A distinct user override (default_texture absent) still applies.
        assert_eq!(resolve(&[], None, &sub(None), Some(h)), Some(h));
    }
}
