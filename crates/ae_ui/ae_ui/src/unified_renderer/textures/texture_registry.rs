// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Read-only frame-snapshot texture registry mapping engine `u64` texture handles to dense GPU
//! `u32` indices (`0` = fallback white quad texture, `1` = unified UI glyph atlas, `2..` =
//! custom sprites & inline icons) for zero-coupling WGPU binding.

use std::collections::BTreeMap;

use ae_plugin_api::ExternalTextureId;

/// Dense texture slot reserved for solid/SDF untextured UI quads (`1x1` white RGBA8).
pub const WHITE_TEXTURE_INDEX: u32 = 0;

/// Dense texture slot reserved for hinted bitmap glyphs (and legacy default glyph alias).
pub const GLYPH_ATLAS_TEXTURE_INDEX: u32 = 1;

/// Dense texture slot reserved for vector MTSDF glyphs (outline, shadow, underlay, large/rotated text).
pub const GLYPH_MSDF_ATLAS_INDEX: u32 = 2;

/// Metadata describing a registered GPU texture inside [`UiTextureRegistry`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiTextureEntry {
    /// Dense bind-group lookup index (`>= 2` for user assets, `0..=1` reserved).
    pub index: u32,
    /// Pixel extent `[width, height]` of the registered GPU texture.
    pub extent: [u32; 2],
}

/// Immutable per-frame lookup snapshot mapping optional `u64` texture IDs to dense `u32` slots.
///
/// Built once per frame so parallel canvas stream builders and pass splitters read texture
/// indices and pixel extents without locking GPU resources (`U8.3` ready).
#[derive(Debug, Clone, Default)]
pub struct UiTextureFrameSnapshot {
    id_to_entry: BTreeMap<u64, UiTextureEntry>,
    atlas_sprite_aliases: BTreeMap<u64, (u64, ae_ui_core::UiAtlasRegion)>,
    total_slots: usize,
}

impl UiTextureFrameSnapshot {
    /// Resolves an optional `u64` texture handle to its dense `u32` GPU slot (`0` fallback).
    #[must_use]
    pub fn resolve_index(&self, texture_id: Option<u64>) -> u32 {
        self.resolve_index_and_uv(texture_id, ae_plugin_api::UiRect::new(0.0, 0.0, 1.0, 1.0))
            .0
    }

    /// Resolves an optional `u64` texture handle and source UV rectangle, remapping packed
    /// static atlas sprite aliases onto the shared atlas GPU texture slot and region UVs.
    #[must_use]
    pub fn resolve_index_and_uv(
        &self,
        texture_id: Option<u64>,
        uv: ae_plugin_api::UiRect,
    ) -> (u32, ae_plugin_api::UiRect) {
        if let Some(id) = texture_id {
            if let Some(entry) = self.id_to_entry.get(&id) {
                return (entry.index, uv);
            }
            if let Some((atlas_id, region)) = self.atlas_sprite_aliases.get(&id)
                && let Some(entry) = self.id_to_entry.get(atlas_id)
            {
                let du = region.uv_max[0] - region.uv_min[0];
                let dv = region.uv_max[1] - region.uv_min[1];
                let remapped = ae_plugin_api::UiRect::new(
                    region.uv_min[0] + uv.min_x * du,
                    region.uv_min[1] + uv.min_y * dv,
                    region.uv_min[0] + uv.max_x * du,
                    region.uv_min[1] + uv.max_y * dv,
                );
                return (entry.index, remapped);
            }
        }
        (WHITE_TEXTURE_INDEX, uv)
    }

    /// Returns registered `[width, height]` pixel extent for `texture_id` if known.
    #[must_use]
    pub fn extent_of(&self, texture_id: u64) -> Option<[u32; 2]> {
        self.id_to_entry.get(&texture_id).map(|e| e.extent)
    }

    /// Total number of valid dense texture slots present in this frame snapshot (`>= 2`).
    #[must_use]
    pub const fn total_slots(&self) -> usize {
        self.total_slots
    }
}

struct GpuTextureBinding {
    _texture: Option<wgpu::Texture>,
    view: wgpu::TextureView,
    bind_group: wgpu::BindGroup,
    extent: [u32; 2],
}

/// Authoritative GPU texture catalog owned by [`crate::UnifiedUiRenderer`].
///
/// Reserves slot `0` for a `1x1` linear white fallback texture and slot `1` for the glyph atlas,
/// then appends or updates custom textures keyed by external `u64` handles at indices `2..`.
pub struct UiTextureRegistry {
    sampler: wgpu::Sampler,
    bind_group_layout: wgpu::BindGroupLayout,
    slots: Vec<GpuTextureBinding>,
    free_slots: Vec<u32>,
    id_to_entry: BTreeMap<u64, UiTextureEntry>,
    atlas_regions: BTreeMap<String, (u64, ae_ui_core::UiAtlasRegion)>,
    atlas_sprite_aliases: BTreeMap<u64, (u64, ae_ui_core::UiAtlasRegion)>,
    version: u64,
}

impl UiTextureRegistry {
    /// Populates `out` with `[width, height]` extents for every registered external texture ID.
    pub fn collect_image_extents(&self, out: &mut BTreeMap<u64, [f32; 2]>) {
        out.clear();
        for (&tex_id, entry) in &self.id_to_entry {
            out.insert(tex_id, [entry.extent[0] as f32, entry.extent[1] as f32]);
        }
    }

    /// Populates `out` with inline `[icon:asset_key] -> atlas_texture_id` mappings.
    pub fn collect_icon_textures(&self, out: &mut BTreeMap<String, u64>) {
        out.clear();
        for (key, (tex_id, _)) in &self.atlas_regions {
            out.insert(key.clone(), *tex_id);
        }
    }

    /// Estimates RGBA8 GPU memory consumed by all owned textures registered under slots `2..`.
    ///
    /// External borrowed views (`_texture.is_none()`) are excluded to avoid double-counting scene
    /// render targets owned by the 3D/2D renderer.
    #[must_use]
    pub fn estimated_vram_bytes(&self) -> u64 {
        self.slots
            .iter()
            .skip(2)
            .filter(|slot| slot._texture.is_some())
            .fold(0_u64, |acc, slot| {
                let bytes = u64::from(slot.extent[0])
                    .saturating_mul(u64::from(slot.extent[1]))
                    .saturating_mul(4);
                acc.saturating_add(bytes)
            })
    }
    /// Creates an initialized registry containing slot `0` (1x1 white fallback) and a temporary
    /// slot `1` placeholder replaced immediately when `glyph_atlas` binds its GPU view.
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bind_group_layout: wgpu::BindGroupLayout,
    ) -> Self {
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Unified UI Linear Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        let white_tex = create_solid_texture(device, queue, "Unified UI White Fallback", [255; 4]);
        let white_view = white_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let white_bg = make_texture_bind_group(device, &bind_group_layout, &white_view, &sampler);

        let atlas_stub_view = white_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let atlas_stub_bg =
            make_texture_bind_group(device, &bind_group_layout, &atlas_stub_view, &sampler);
        let msdf_stub_view = white_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let msdf_stub_bg =
            make_texture_bind_group(device, &bind_group_layout, &msdf_stub_view, &sampler);

        let slots = vec![
            GpuTextureBinding {
                _texture: Some(white_tex),
                view: white_view,
                bind_group: white_bg,
                extent: [1, 1],
            },
            GpuTextureBinding {
                _texture: None,
                view: atlas_stub_view,
                bind_group: atlas_stub_bg,
                extent: [1, 1],
            },
            GpuTextureBinding {
                _texture: None,
                view: msdf_stub_view,
                bind_group: msdf_stub_bg,
                extent: [1, 1],
            },
        ];

        Self {
            sampler,
            bind_group_layout,
            slots,
            free_slots: Vec::new(),
            id_to_entry: BTreeMap::new(),
            atlas_regions: BTreeMap::new(),
            atlas_sprite_aliases: BTreeMap::new(),
            version: 1,
        }
    }

    /// Binds a derived `region_sprite_id` (`UiImage::sprite_id`) to a packed static atlas region.
    pub fn register_atlas_sprite_alias(
        &mut self,
        region_sprite_id: u64,
        atlas_sprite_id: u64,
        region: ae_ui_core::UiAtlasRegion,
    ) {
        self.atlas_sprite_aliases
            .insert(region_sprite_id, (atlas_sprite_id, region));
    }

    /// Stores validated [`ae_ui_core::UiAtlasManifest`] regions mapped to `atlas_sprite_id`.
    pub fn register_atlas_manifest(
        &mut self,
        atlas_sprite_id: u64,
        manifest: &ae_ui_core::UiAtlasManifest,
    ) -> usize {
        for region in &manifest.regions {
            self.atlas_regions
                .insert(region.id.clone(), (atlas_sprite_id, region.clone()));
        }
        manifest.regions.len()
    }

    /// Looks up a previously registered static atlas sub-region by string ID.
    #[must_use]
    pub fn resolve_atlas_region(
        &self,
        region_id: &str,
    ) -> Option<(u64, &ae_ui_core::UiAtlasRegion)> {
        self.atlas_regions
            .get(region_id)
            .map(|(sprite_id, r)| (*sprite_id, r))
    }

    /// Rebinds slot [`GLYPH_ATLAS_TEXTURE_INDEX`] (`1`) to the live hinted bitmap glyph atlas view.
    pub fn set_glyph_atlas_view(
        &mut self,
        device: &wgpu::Device,
        view: &wgpu::TextureView,
        extent: [u32; 2],
    ) {
        let bg = make_texture_bind_group(device, &self.bind_group_layout, view, &self.sampler);
        self.slots[GLYPH_ATLAS_TEXTURE_INDEX as usize] = GpuTextureBinding {
            _texture: None,
            view: view.clone(),
            bind_group: bg,
            extent: [extent[0].max(1), extent[1].max(1)],
        };
        self.version = self.version.wrapping_add(1);
    }

    /// Rebinds slot [`GLYPH_MSDF_ATLAS_INDEX`] (`2`) to the live vector MTSDF glyph atlas view.
    pub fn set_msdf_atlas_view(
        &mut self,
        device: &wgpu::Device,
        view: &wgpu::TextureView,
        extent: [u32; 2],
    ) {
        let bg = make_texture_bind_group(device, &self.bind_group_layout, view, &self.sampler);
        self.slots[GLYPH_MSDF_ATLAS_INDEX as usize] = GpuTextureBinding {
            _texture: None,
            view: view.clone(),
            bind_group: bg,
            extent: [extent[0].max(1), extent[1].max(1)],
        };
        self.version = self.version.wrapping_add(1);
    }

    /// Registers or replaces an external texture view keyed by `external_id`, returning its dense
    /// `u32` GPU slot (`>= 3`), recycling previously unregistered slots when available.
    pub fn register_texture_view(
        &mut self,
        device: &wgpu::Device,
        external_id: u64,
        view: &wgpu::TextureView,
        extent: [u32; 2],
    ) -> u32 {
        let safe_extent = [extent[0].max(1), extent[1].max(1)];
        let bg = make_texture_bind_group(device, &self.bind_group_layout, view, &self.sampler);
        self.version = self.version.wrapping_add(1);
        if let Some(existing) = self.id_to_entry.get_mut(&external_id) {
            existing.extent = safe_extent;
            let idx = existing.index;
            self.slots[idx as usize] = GpuTextureBinding {
                _texture: None,
                view: view.clone(),
                bind_group: bg,
                extent: safe_extent,
            };
            return idx;
        }
        let idx = if let Some(reused) = self.free_slots.pop() {
            self.slots[reused as usize] = GpuTextureBinding {
                _texture: None,
                view: view.clone(),
                bind_group: bg,
                extent: safe_extent,
            };
            reused
        } else {
            let next = u32::try_from(self.slots.len()).unwrap_or(WHITE_TEXTURE_INDEX);
            self.slots.push(GpuTextureBinding {
                _texture: None,
                view: view.clone(),
                bind_group: bg,
                extent: safe_extent,
            });
            next
        };
        self.id_to_entry.insert(
            external_id,
            UiTextureEntry {
                index: idx,
                extent: safe_extent,
            },
        );
        idx
    }

    /// Type-safe wrapper registering an externally owned render-target surface (`3D` preview/video).
    pub fn register_external_surface(
        &mut self,
        device: &wgpu::Device,
        id: ExternalTextureId,
        view: &wgpu::TextureView,
        extent: [u32; 2],
    ) -> u32 {
        self.register_texture_view(device, id.0, view, extent)
    }

    /// Unregisters an externally owned texture handle and returns its dense slot to the free list.
    ///
    /// Returns `true` if the handle was registered and released.
    pub fn unregister_external_surface(
        &mut self,
        device: &wgpu::Device,
        id: ExternalTextureId,
    ) -> bool {
        let Some(entry) = self.id_to_entry.remove(&id.0) else {
            return false;
        };
        if (entry.index as usize) >= 3 && (entry.index as usize) < self.slots.len() {
            let stub_view = self.slots[WHITE_TEXTURE_INDEX as usize]
                ._texture
                .as_ref()
                .map(|t| t.create_view(&wgpu::TextureViewDescriptor::default()));
            if let Some(view) = stub_view {
                self.slots[entry.index as usize] = GpuTextureBinding {
                    _texture: None,
                    bind_group: make_texture_bind_group(
                        device,
                        &self.bind_group_layout,
                        &view,
                        &self.sampler,
                    ),
                    view,
                    extent: [1, 1],
                };
                self.version = self.version.wrapping_add(1);
            }
            self.free_slots.push(entry.index);
        }
        true
    }

    /// Creates and registers an owned RGBA8 GPU texture from raw pixel bytes (`4 * width * height`).
    ///
    /// Returns `None` without mutating the registry if dimensions are zero or `rgba.len()` does
    /// not match `4 * width * height`.
    pub fn register_rgba8_pixels(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        external_id: u64,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Option<u32> {
        let expected = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        if width == 0 || height == 0 || rgba.len() != expected {
            return None;
        }
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Unified UI Registered RGBA8 Texture"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * width),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let idx = self.register_texture_view(device, external_id, &view, [width, height]);
        self.slots[idx as usize]._texture = Some(tex);
        Some(idx)
    }

    /// Produces an immutable frame snapshot of all registered texture slots for pass planning.
    #[must_use]
    pub fn snapshot(&self) -> UiTextureFrameSnapshot {
        UiTextureFrameSnapshot {
            id_to_entry: self.id_to_entry.clone(),
            atlas_sprite_aliases: self.atlas_sprite_aliases.clone(),
            total_slots: self.slots.len(),
        }
    }

    /// Returns the `@group(1)` GPU bind group for dense slot `index` (`WHITE_TEXTURE_INDEX` if OOB).
    #[must_use]
    pub fn bind_group(&self, index: u32) -> &wgpu::BindGroup {
        self.slots
            .get(index as usize)
            .map_or(&self.slots[WHITE_TEXTURE_INDEX as usize].bind_group, |s| {
                &s.bind_group
            })
    }

    /// Returns `[width, height]` pixel extent stored for dense `slot_index` if valid.
    #[must_use]
    pub fn slot_extent(&self, slot_index: u32) -> Option<[u32; 2]> {
        self.slots.get(slot_index as usize).map(|s| s.extent)
    }

    /// Total number of bound dense slots (`>= 2`).
    #[must_use]
    pub const fn slot_count(&self) -> usize {
        self.slots.len()
    }

    /// Monotonically incremented revision bumped whenever any texture slot changes.
    #[must_use]
    pub const fn version(&self) -> u64 {
        self.version
    }

    /// Borrows the slot `0` white fallback texture view used to pad bindless descriptor arrays.
    #[must_use]
    pub fn white_view(&self) -> &wgpu::TextureView {
        &self.slots[WHITE_TEXTURE_INDEX as usize].view
    }

    /// Appends every live slot's [`wgpu::TextureView`] in dense slot order into `out`.
    pub(crate) fn collect_views<'a>(&'a self, out: &mut Vec<&'a wgpu::TextureView>) {
        out.clear();
        out.extend(self.slots.iter().map(|s| &s.view));
    }
}

fn create_solid_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    rgba: [u8; 4],
) -> wgpu::Texture {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    tex
}

fn make_texture_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Unified UI Texture BindGroup"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}
