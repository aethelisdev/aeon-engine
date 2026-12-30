// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Bind-group layouts, dual wrap samplers, and `PbrMaterial` ECS channel binding helpers
//! for [`ae_plugin_api::LineRenderer`] color and cutout shadow pipelines.
//!
//! Reuses [`crate::render::resources::PbrFallbackTextures`] so no duplicate 1x1 fallback
//! textures are allocated on the GPU.

use super::uniforms::{LineDepthMode, LineSamplerMode};
use crate::asset::{AssetHandle, AssetStorage};
use crate::render::resources::PbrFallbackTextures;
use crate::render::types::TextureAsset;
use ae_pbr::{PbrMaterialUniform, material_texture_mask};
use ae_plugin_api::PbrMaterial;
use std::collections::HashMap;
use wgpu::util::DeviceExt;

/// Resolves the active albedo/mask texture handle (`line.texture` falling back to `PbrMaterial`).
#[inline]
#[must_use]
pub(crate) fn resolve_line_albedo_handle(
    line_texture: Option<AssetHandle>,
    pbr_material: Option<&PbrMaterial>,
) -> Option<AssetHandle> {
    line_texture.or_else(|| pbr_material.and_then(|m| m.albedo_texture))
}

/// Inserts or refreshes a cached `@group(1)` opaque uniform bind group keyed by `entity_id`.
///
/// Shared across shadow-pass and Z-prepass caches to eliminate duplicated bind-group boilerplate.
pub(crate) fn upsert_group1_uniform_bg(
    cache: &mut HashMap<u64, (wgpu::BindGroup, u64)>,
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    entity_id: u64,
    line_uniform_buffer: &wgpu::Buffer,
    frame_stamp: u64,
) {
    match cache.entry(entity_id) {
        std::collections::hash_map::Entry::Occupied(mut occ) => {
            occ.get_mut().1 = frame_stamp;
        }
        std::collections::hash_map::Entry::Vacant(slot) => {
            let bg = create_line_shadow_uniform_bind_group(device, layout, line_uniform_buffer);
            slot.insert((bg, frame_stamp));
        }
    }
}

/// Cache key identifying a `@group(1)` cutout bind group across `ShadowDepth` and Z-Prepass.
///
/// Tracks revisions and sampler modes for both `uv0` (`line.texture`) and `uv1` (`line.uv1.texture`)
/// so hot-reloading or replacing either mask texture refreshes cutout silhouettes immediately.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Group1CutoutBgKey {
    /// Owning ECS entity identifier bits.
    pub entity_id: u64,
    /// Primary albedo/mask texture handle (`line.texture` falling back to `PbrMaterial`).
    pub texture: Option<AssetHandle>,
    /// Asset revision for `texture` (`0` when unset or missing).
    pub texture_rev: u64,
    /// Sampler wrap mode for `uv0`.
    pub sampler_mode: LineSamplerMode,
    /// Secondary UV1 mask texture handle (`line.uv1.texture`).
    pub uv1_texture: Option<AssetHandle>,
    /// Asset revision for `uv1_texture` (`0` when unset or missing).
    pub uv1_texture_rev: u64,
    /// Sampler wrap mode for `uv1`.
    pub uv1_sampler_mode: LineSamplerMode,
}

/// Inserts or refreshes a cached `@group(1)` cutout bind group (`uniform + albedo + sampler`).
pub(crate) fn upsert_group1_cutout_bg(
    cache: &mut HashMap<Group1CutoutBgKey, (wgpu::BindGroup, u64)>,
    device: &wgpu::Device,
    desc: LineShadowCutoutBindGroupDesc<'_>,
    key: Group1CutoutBgKey,
    frame_stamp: u64,
) {
    match cache.entry(key) {
        std::collections::hash_map::Entry::Occupied(mut occ) => {
            occ.get_mut().1 = frame_stamp;
        }
        std::collections::hash_map::Entry::Vacant(slot) => {
            let bg = create_line_shadow_cutout_bind_group(device, desc);
            slot.insert((bg, frame_stamp));
        }
    }
}

/// Resolves `(handle, revision)` for cache keys guarding texture hot-reloads and replacements.
///
/// Shared across shadow, prepass, and color-pass bind-group caches to eliminate duplicated lookups.
#[inline]
#[must_use]
pub(crate) fn texture_revision(
    textures: &AssetStorage<TextureAsset>,
    handle: Option<AssetHandle>,
) -> (Option<AssetHandle>, u64) {
    let rev = handle
        .and_then(|h| textures.get(h).map(|t| t.revision))
        .unwrap_or(0);
    (handle, rev)
}

/// Inserts or updates a cached GPU uniform buffer keyed by `key`, skipping `queue.write_buffer`
/// whenever the serialized value matches the last uploaded snapshot.
///
/// Shared by shadow-cutout and color-pass line preparation caches to avoid duplicated buffer
/// lifecycle logic.
pub(crate) fn upsert_cached_uniform<'a, K, T>(
    cache: &'a mut HashMap<K, (wgpu::Buffer, T, u64)>,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    key: K,
    value: T,
    frame_stamp: u64,
    label: &str,
) -> &'a wgpu::Buffer
where
    K: Copy + Eq + std::hash::Hash,
    T: Copy + PartialEq + bytemuck::Pod,
{
    let (buf, prev, stamp) = cache.entry(key).or_insert_with(|| {
        let created = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: bytemuck::bytes_of(&value),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        (created, value, frame_stamp)
    });
    if *prev != value {
        queue.write_buffer(buf, 0, bytemuck::bytes_of(&value));
        *prev = value;
    }
    *stamp = frame_stamp;
    buf
}

/// Reusable bind-group layouts for line color (`@group(3)`) and cutout shadow (`@group(1)`) passes.
pub struct LineBindGroupLayouts {
    /// `@group(3)` depth-free layout for writable-depth `Opaque` and `Cutout` passes.
    pub draw_bgl_no_depth: wgpu::BindGroupLayout,
    /// `@group(3)` layout for `msaa_samples == 1` or resolved `1x` depth (`texture_depth_2d`).
    pub draw_bgl_single: wgpu::BindGroupLayout,
    /// `@group(3)` layout for `msaa_samples > 1` (`texture_depth_multisampled_2d`).
    pub draw_bgl_msaa: wgpu::BindGroupLayout,
    /// `@group(1)` layout for non-cutout opaque `ShadowDepth` passes (uniform transform only).
    pub shadow_uniform_bgl: wgpu::BindGroupLayout,
    /// `@group(1)` layout for alpha-tested `ShadowDepth` cutout passes (no scene depth hazard).
    pub shadow_cutout_bgl: wgpu::BindGroupLayout,
}

impl LineBindGroupLayouts {
    /// Allocates all three color-pass `@group(3)` layouts and both shadow `@group(1)` layouts.
    #[must_use]
    pub fn new(device: &wgpu::Device) -> Self {
        Self {
            draw_bgl_no_depth: create_draw_bgl(device, LineDepthMode::Disabled),
            draw_bgl_single: create_draw_bgl(device, LineDepthMode::SingleSample),
            draw_bgl_msaa: create_draw_bgl(device, LineDepthMode::Multisampled),
            shadow_uniform_bgl: create_shadow_uniform_bgl(device),
            shadow_cutout_bgl: create_shadow_cutout_bgl(device),
        }
    }

    /// Returns the `@group(3)` layout matching `depth_mode`.
    #[inline]
    #[must_use]
    pub const fn draw_layout(&self, depth_mode: LineDepthMode) -> &wgpu::BindGroupLayout {
        match depth_mode {
            LineDepthMode::Disabled => &self.draw_bgl_no_depth,
            LineDepthMode::SingleSample => &self.draw_bgl_single,
            LineDepthMode::Multisampled => &self.draw_bgl_msaa,
        }
    }
}

fn uniform_entry(binding: u32, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn texture_2d_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            multisampled: false,
            view_dimension: wgpu::TextureViewDimension::D2,
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
        },
        count: None,
    }
}

fn create_draw_bgl(device: &wgpu::Device, depth_mode: LineDepthMode) -> wgpu::BindGroupLayout {
    let label = match depth_mode {
        LineDepthMode::Disabled => "line_draw_bind_group_layout_no_depth",
        LineDepthMode::SingleSample => "line_draw_bind_group_layout_single",
        LineDepthMode::Multisampled => "line_draw_bind_group_layout_msaa",
    };
    let mut entries = Vec::with_capacity(12);
    entries.push(uniform_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT)); // LineDrawUniform
    entries.push(texture_2d_entry(1)); // line_texture
    entries.push(wgpu::BindGroupLayoutEntry {
        binding: 2,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    });
    if !matches!(depth_mode, LineDepthMode::Disabled) {
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: 3,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                multisampled: matches!(depth_mode, LineDepthMode::Multisampled),
                view_dimension: wgpu::TextureViewDimension::D2,
                sample_type: wgpu::TextureSampleType::Depth,
            },
            count: None,
        });
    }
    entries.push(uniform_entry(4, wgpu::ShaderStages::FRAGMENT)); // PbrMaterialUniform
    entries.push(texture_2d_entry(5)); // t_normal
    entries.push(texture_2d_entry(6)); // t_metallic_roughness
    entries.push(texture_2d_entry(7)); // t_emissive
    entries.push(texture_2d_entry(8)); // t_ao
    entries.push(texture_2d_entry(9)); // line_uv1_texture
    entries.push(wgpu::BindGroupLayoutEntry {
        binding: 10,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    });
    entries.push(wgpu::BindGroupLayoutEntry {
        binding: 11,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    });

    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &entries,
    })
}

fn create_shadow_uniform_bgl(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("line_shadow_uniform_bind_group_layout"),
        entries: &[uniform_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT)],
    })
}

fn create_shadow_cutout_bgl(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("line_shadow_cutout_bind_group_layout"),
        entries: &[
            uniform_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT), // LineDrawUniform
            texture_2d_entry(1),                                   // line_texture
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            texture_2d_entry(3), // line_uv1_texture
            wgpu::BindGroupLayoutEntry {
                binding: 4,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

/// Ribbon samplers covering `uv0`/`uv1` wrap rules and tiling `PbrMaterial` channel maps.
pub struct LineSamplers {
    /// `ClampToEdge` on both U and V (`Stretch` without U scroll).
    pub clamp_uv: wgpu::Sampler,
    /// `Repeat` on U, `ClampToEdge` on V (`Tile`, `DistributePerSegment`, or U scroll).
    pub repeat_u_clamp_v: wgpu::Sampler,
    /// `Repeat` on both U and V for tiling lit PBR normal/MR/emissive/AO maps.
    pub repeat_uv: wgpu::Sampler,
}

impl LineSamplers {
    /// Creates filtering samplers with linear mip filtering on `device`.
    #[must_use]
    pub fn new(device: &wgpu::Device) -> Self {
        let make =
            |label: &str, address_mode_u: wgpu::AddressMode, address_mode_v: wgpu::AddressMode| {
                device.create_sampler(&wgpu::SamplerDescriptor {
                    label: Some(label),
                    address_mode_u,
                    address_mode_v,
                    address_mode_w: wgpu::AddressMode::ClampToEdge,
                    mag_filter: wgpu::FilterMode::Linear,
                    min_filter: wgpu::FilterMode::Linear,
                    mipmap_filter: wgpu::MipmapFilterMode::Linear,
                    anisotropy_clamp: 4,
                    ..Default::default()
                })
            };
        Self {
            clamp_uv: make(
                "Line Sampler ClampUV",
                wgpu::AddressMode::ClampToEdge,
                wgpu::AddressMode::ClampToEdge,
            ),
            repeat_u_clamp_v: make(
                "Line Sampler RepeatU ClampV",
                wgpu::AddressMode::Repeat,
                wgpu::AddressMode::ClampToEdge,
            ),
            repeat_uv: make(
                "Line Sampler RepeatUV",
                wgpu::AddressMode::Repeat,
                wgpu::AddressMode::Repeat,
            ),
        }
    }

    /// Returns the sampler matching `mode`.
    #[inline]
    #[must_use]
    pub const fn get(&self, mode: LineSamplerMode) -> &wgpu::Sampler {
        match mode {
            LineSamplerMode::ClampUV => &self.clamp_uv,
            LineSamplerMode::RepeatUClampV => &self.repeat_u_clamp_v,
        }
    }
}

/// Resolved texture views bound into a lit line's `@group(3)` descriptor.
pub struct LineMaterialTextures<'a> {
    /// Albedo / mask texture bound to `@binding(1)`.
    pub albedo: &'a wgpu::TextureView,
    /// Tangent-space normal map bound to `@binding(5)`.
    pub normal: &'a wgpu::TextureView,
    /// Metallic (`B`) / roughness (`G`) map bound to `@binding(6)`.
    pub metallic_roughness: &'a wgpu::TextureView,
    /// Emissive radiance map bound to `@binding(7)`.
    pub emissive: &'a wgpu::TextureView,
    /// Baked ambient occlusion map bound to `@binding(8)`.
    pub ao: &'a wgpu::TextureView,
    /// Secondary UV1 texture view bound at `@binding(9)` (defaults to 1×1 white).
    pub uv1: &'a wgpu::TextureView,
}

impl<'a> LineMaterialTextures<'a> {
    /// Resolves `line_texture` and optional ECS [`PbrMaterial`] texture slots against
    /// `textures`, falling back cleanly to shared 1x1 `fallbacks`.
    #[must_use]
    pub fn resolve(
        line_texture: Option<AssetHandle>,
        uv1_texture: Option<AssetHandle>,
        pbr_material: Option<&PbrMaterial>,
        textures: &'a AssetStorage<TextureAsset>,
        fallbacks: &'a PbrFallbackTextures,
    ) -> Self {
        let lookup = |handle: Option<AssetHandle>, fallback: &'a wgpu::TextureView| {
            handle
                .and_then(|h| textures.get(h))
                .map_or(fallback, |tex| &tex.view)
        };
        let albedo_handle = resolve_line_albedo_handle(line_texture, pbr_material);
        Self {
            albedo: lookup(albedo_handle, &fallbacks.white_albedo),
            normal: lookup(
                pbr_material.and_then(|m| m.normal_texture),
                &fallbacks.flat_normal,
            ),
            metallic_roughness: lookup(
                pbr_material.and_then(|m| m.metallic_roughness_texture),
                &fallbacks.metallic_roughness,
            ),
            emissive: lookup(
                pbr_material.and_then(|m| m.emissive_texture),
                &fallbacks.emissive,
            ),
            ao: lookup(pbr_material.and_then(|m| m.ao_texture), &fallbacks.ao),
            uv1: lookup(uv1_texture, &fallbacks.white_albedo),
        }
    }
}

/// Computes the [`PbrMaterialUniform`] and channel bitmask for a lit line referencing an ECS
/// [`PbrMaterial`] component (owned by the same entity or `material_source`).
///
/// Channel contract exposed to `line_ribbon.wgsl`:
/// - `NORMAL` (`t_normal` at `@binding(5)`)
/// - `METALLIC_ROUGHNESS` (`t_metallic_roughness` at `@binding(6)`)
/// - `EMISSIVE` (`t_emissive` at `@binding(7)`)
/// - `AO` (`t_ao` at `@binding(8)`)
#[must_use]
pub fn resolve_line_pbr_material_uniform(
    pbr_material: Option<&PbrMaterial>,
    textures: &AssetStorage<TextureAsset>,
) -> PbrMaterialUniform {
    let Some(mat) = pbr_material else {
        return PbrMaterialUniform::default();
    };
    let is_live = |h: Option<AssetHandle>| h.is_some_and(|handle| textures.get(handle).is_some());
    let mut mask = 0u32;
    if is_live(mat.normal_texture) {
        mask |= material_texture_mask::NORMAL;
    }
    if is_live(mat.metallic_roughness_texture) {
        mask |= material_texture_mask::METALLIC_ROUGHNESS;
    }
    if is_live(mat.emissive_texture) {
        mask |= material_texture_mask::EMISSIVE;
    }
    if is_live(mat.ao_texture) {
        mask |= material_texture_mask::AO;
    }
    PbrMaterialUniform::from_component(mat, mask)
}

/// Input bundle for creating a `@group(3)` color-pass bind group for a line draw batch.
pub struct LineDrawBindGroupDesc<'a> {
    /// Target layout matching `scene_depth_view`'s sample count.
    pub layout: &'a wgpu::BindGroupLayout,
    /// Per-draw `LineDrawUniform` GPU buffer.
    pub line_uniform_buffer: &'a wgpu::Buffer,
    /// Resolved line albedo/mask and lit PBR texture views.
    pub textures: LineMaterialTextures<'a>,
    /// Selected sampler matching `LineSamplerMode`.
    pub sampler: &'a wgpu::Sampler,
    /// Secondary UV1 sampler bound to `@binding(10)`.
    pub uv1_sampler: &'a wgpu::Sampler,
    /// Repeating PBR channel sampler bound to `@binding(11)`.
    pub material_sampler: &'a wgpu::Sampler,
    /// Read-only scene depth view (`None` for [`LineDepthMode::Disabled`] `Opaque`/`Cutout`).
    pub scene_depth_view: Option<&'a wgpu::TextureView>,
    /// `PbrMaterialUniform` GPU buffer bound to `@binding(4)`.
    pub material_uniform_buffer: &'a wgpu::Buffer,
}

/// Creates a `@group(3)` bind group for a ribbon color draw.
#[must_use]
pub fn create_line_draw_bind_group(
    device: &wgpu::Device,
    desc: LineDrawBindGroupDesc<'_>,
) -> wgpu::BindGroup {
    let mut entries = Vec::with_capacity(12);
    entries.push(wgpu::BindGroupEntry {
        binding: 0,
        resource: desc.line_uniform_buffer.as_entire_binding(),
    });
    entries.push(wgpu::BindGroupEntry {
        binding: 1,
        resource: wgpu::BindingResource::TextureView(desc.textures.albedo),
    });
    entries.push(wgpu::BindGroupEntry {
        binding: 2,
        resource: wgpu::BindingResource::Sampler(desc.sampler),
    });
    if let Some(depth_view) = desc.scene_depth_view {
        entries.push(wgpu::BindGroupEntry {
            binding: 3,
            resource: wgpu::BindingResource::TextureView(depth_view),
        });
    }
    entries.push(wgpu::BindGroupEntry {
        binding: 4,
        resource: desc.material_uniform_buffer.as_entire_binding(),
    });
    entries.push(wgpu::BindGroupEntry {
        binding: 5,
        resource: wgpu::BindingResource::TextureView(desc.textures.normal),
    });
    entries.push(wgpu::BindGroupEntry {
        binding: 6,
        resource: wgpu::BindingResource::TextureView(desc.textures.metallic_roughness),
    });
    entries.push(wgpu::BindGroupEntry {
        binding: 7,
        resource: wgpu::BindingResource::TextureView(desc.textures.emissive),
    });
    entries.push(wgpu::BindGroupEntry {
        binding: 8,
        resource: wgpu::BindingResource::TextureView(desc.textures.ao),
    });
    entries.push(wgpu::BindGroupEntry {
        binding: 9,
        resource: wgpu::BindingResource::TextureView(desc.textures.uv1),
    });
    entries.push(wgpu::BindGroupEntry {
        binding: 10,
        resource: wgpu::BindingResource::Sampler(desc.uv1_sampler),
    });
    entries.push(wgpu::BindGroupEntry {
        binding: 11,
        resource: wgpu::BindingResource::Sampler(desc.material_sampler),
    });

    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("line_draw_bind_group"),
        layout: desc.layout,
        entries: &entries,
    })
}

/// Input bundle for creating a `@group(1)` bind group used by cutout `ShadowDepth` and Z-Prepass draws.
pub struct LineShadowCutoutBindGroupDesc<'a> {
    /// Cutout shadow layout (`LineBindGroupLayouts::shadow_cutout_bgl`).
    pub layout: &'a wgpu::BindGroupLayout,
    /// Per-draw `LineDrawUniform` GPU buffer.
    pub line_uniform_buffer: &'a wgpu::Buffer,
    /// Albedo / mask texture view bound to `@binding(1)`.
    pub albedo_view: &'a wgpu::TextureView,
    /// Filtering sampler matching `LineSamplerMode`.
    pub sampler: &'a wgpu::Sampler,
    /// Secondary UV1 mask texture view bound to `@binding(3)`.
    pub uv1_view: &'a wgpu::TextureView,
    /// Filtering sampler matching `uv1_sampler_mode` bound to `@binding(4)`.
    pub uv1_sampler: &'a wgpu::Sampler,
}

/// Creates a `@group(1)` uniform-only bind group for opaque `ShadowDepth` ribbon passes.
#[must_use]
pub fn create_line_shadow_uniform_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    line_uniform_buffer: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("line_shadow_uniform_bind_group"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: line_uniform_buffer.as_entire_binding(),
        }],
    })
}

/// Creates a `@group(1)` bind group for alpha-tested `ShadowDepth` and Z-Prepass ribbon passes.
#[must_use]
pub fn create_line_shadow_cutout_bind_group(
    device: &wgpu::Device,
    desc: LineShadowCutoutBindGroupDesc<'_>,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("line_shadow_cutout_bind_group"),
        layout: desc.layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: desc.line_uniform_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(desc.albedo_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(desc.sampler),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(desc.uv1_view),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::Sampler(desc.uv1_sampler),
            },
        ],
    })
}
