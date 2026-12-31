// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.
use crate::render::RenderState;
use crate::render::types::TextureAsset;

impl RenderState {
    pub const MAX_TEXTURE_SIZE: u32 = 8192;

    /// Loads a texture from disk using `ae_texture` CPU parsing and uploads it to the GPU.
    ///
    /// Checks path security, deduplicates paths, parses RGBA pixels on CPU via `ae_texture`,
    /// and constructs the WGPU texture, sampler, and bind group.
    pub fn load_texture(
        &self,
        assets: &mut crate::asset::AssetManager,
        path: &str,
    ) -> crate::asset::AssetHandle {
        self.load_texture_with_color_space(assets, path, ae_texture::ColorSpace::Srgb)
    }

    /// Loads a disk texture in linear space when `linear` is `true` (normals/roughness/AO) or
    /// sRGB when `false` (albedo/emissive).
    pub fn load_texture_with_linearity(
        &self,
        assets: &mut crate::asset::AssetManager,
        path: &str,
        linear: bool,
    ) -> crate::asset::AssetHandle {
        let cs = if linear {
            ae_texture::ColorSpace::Linear
        } else {
            ae_texture::ColorSpace::Srgb
        };
        self.load_texture_with_color_space(assets, path, cs)
    }

    /// Loads a disk texture using an explicit [`ae_texture::ColorSpace`] (`Srgb` for albedo/emissive,
    /// `Linear` for normal, metallic-roughness, or occlusion maps) and uploads it to VRAM.
    pub fn load_texture_with_color_space(
        &self,
        assets: &mut crate::asset::AssetManager,
        path: &str,
        color_space: ae_texture::ColorSpace,
    ) -> crate::asset::AssetHandle {
        if !ae_texture::is_safe_path(path) {
            core::hint::cold_path();
            log::error!(
                "[SECURITY ERROR] Blocked unsafe texture load path: {}",
                path
            );
            return crate::asset::AssetHandle::default();
        }

        // --- DEDUPLICATION LOGIC ---
        let canonical_path = match std::fs::canonicalize(path) {
            Ok(p) => p,
            Err(e) => {
                core::hint::cold_path();
                log::error!(
                    "[ERROR] Failed to canonicalize texture path '{}': {}",
                    path,
                    e
                );
                return crate::asset::AssetHandle::default();
            }
        };
        let is_loaded = assets
            .texture_path_map
            .get(&canonical_path)
            .copied()
            .filter(|&id| assets.textures.get(id).is_some());
        if let Some(id) = is_loaded {
            if let Ok(cpu_data) = ae_texture::parse_texture_file(path, color_space) {
                self.reload_cpu_texture_data(assets, &canonical_path, cpu_data);
            }
            return id;
        }

        let cpu_data = match ae_texture::parse_texture_file(path, color_space) {
            Ok(data) => data,
            Err(e) => {
                core::hint::cold_path();
                log::error!("{}", e);
                return crate::asset::AssetHandle::default();
            }
        };

        self.upload_cpu_texture_data(assets, canonical_path, cpu_data, path)
    }

    /// Constructs a WGPU GPU `TextureAsset` (Texture, Sampler, BindGroup) from CPU texture data.
    ///
    /// Writes all mipmap levels to VRAM and configures sampling according to `SamplerConfig`.
    pub fn build_gpu_texture_asset(
        &self,
        mut cpu_data: ae_texture::CpuTextureData,
        original_path: &str,
    ) -> TextureAsset {
        if cpu_data.mipmaps.is_empty() {
            cpu_data.generate_mipmaps();
        }

        let max_dim = self
            .device
            .limits()
            .max_texture_dimension_2d
            .min(MAX_UNCOOKED_TEXTURE_DIM);
        let base_mip_idx = select_upload_mip_start(&cpu_data.mipmaps, max_dim);
        let upload_mips = &cpu_data.mipmaps[base_mip_idx..];
        let base_mip = &upload_mips[0];
        if base_mip_idx > 0 {
            log::info!(
                "Clamping oversized texture '{}' from {}x{} to {}x{} (mip {}, limit {})",
                original_path,
                cpu_data.width,
                cpu_data.height,
                base_mip.width,
                base_mip.height,
                base_mip_idx,
                max_dim
            );
        }

        let mip_level_count = upload_mips.len().max(1) as u32;
        let texture_size = wgpu::Extent3d {
            width: base_mip.width,
            height: base_mip.height,
            depth_or_array_layers: 1,
        };

        let format = match cpu_data.color_space {
            ae_texture::ColorSpace::Srgb => wgpu::TextureFormat::Rgba8UnormSrgb,
            ae_texture::ColorSpace::Linear => wgpu::TextureFormat::Rgba8Unorm,
        };

        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            size: texture_size,
            mip_level_count,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            label: Some(original_path),
            view_formats: &[],
        });

        for (level_idx, mip_level) in upload_mips.iter().enumerate() {
            let mip_size = wgpu::Extent3d {
                width: mip_level.width,
                height: mip_level.height,
                depth_or_array_layers: 1,
            };

            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: level_idx as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &mip_level.bytes,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * mip_level.width),
                    rows_per_image: Some(mip_level.height),
                },
                mip_size,
            );
        }

        let wrap_u = match cpu_data.sampler_config.wrap_u {
            ae_texture::WrapMode::ClampToEdge => wgpu::AddressMode::ClampToEdge,
            ae_texture::WrapMode::Repeat => wgpu::AddressMode::Repeat,
            ae_texture::WrapMode::MirrorRepeat => wgpu::AddressMode::MirrorRepeat,
        };
        let wrap_v = match cpu_data.sampler_config.wrap_v {
            ae_texture::WrapMode::ClampToEdge => wgpu::AddressMode::ClampToEdge,
            ae_texture::WrapMode::Repeat => wgpu::AddressMode::Repeat,
            ae_texture::WrapMode::MirrorRepeat => wgpu::AddressMode::MirrorRepeat,
        };
        let mag_filter = match cpu_data.sampler_config.mag_filter {
            ae_texture::FilterMode::Nearest => wgpu::FilterMode::Nearest,
            ae_texture::FilterMode::Linear => wgpu::FilterMode::Linear,
        };
        let min_filter = match cpu_data.sampler_config.min_filter {
            ae_texture::FilterMode::Nearest => wgpu::FilterMode::Nearest,
            ae_texture::FilterMode::Linear => wgpu::FilterMode::Linear,
        };
        let mipmap_filter = match cpu_data.sampler_config.mipmap_filter {
            ae_texture::FilterMode::Nearest => wgpu::MipmapFilterMode::Nearest,
            ae_texture::FilterMode::Linear => wgpu::MipmapFilterMode::Linear,
        };

        let texture_view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = self.device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wrap_u,
            address_mode_v: wrap_v,
            address_mode_w: wrap_u,
            mag_filter,
            min_filter,
            mipmap_filter,
            anisotropy_clamp: cpu_data.sampler_config.anisotropy_clamp.clamp(1, 16),
            ..Default::default()
        });

        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            layout: &self.texture_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&texture_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
            label: Some(original_path),
        });

        TextureAsset {
            view: texture_view,
            sampler,
            bind_group,
            revision: 0,
            source_path: original_path.to_string(),
            width: base_mip.width,
            height: base_mip.height,
        }
    }

    /// Uploads CPU texture pixel data (`ae_texture::CpuTextureData`) into a newly created WGPU texture.
    ///
    /// Registers the texture asset in `AssetManager` with path deduplication.
    pub fn upload_cpu_texture_data(
        &self,
        assets: &mut crate::asset::AssetManager,
        canonical_path: std::path::PathBuf,
        cpu_data: ae_texture::CpuTextureData,
        original_path: &str,
    ) -> crate::asset::AssetHandle {
        if let Some(&id) = assets.texture_path_map.get(&canonical_path)
            && assets.textures.get(id).is_some()
        {
            return id;
        }

        let asset = self.build_gpu_texture_asset(cpu_data, original_path);
        let handle = assets.textures.insert(asset);
        assets.texture_path_map.insert(canonical_path, handle);
        handle
    }

    /// Reloads a modified texture asset from disk live on VRAM.
    /// Re-parses CPU data via `ae_texture`, updates the GPU texture bind group in-place, and preserves the handle.
    pub fn reload_cpu_texture_data(
        &self,
        assets: &mut crate::asset::AssetManager,
        canonical_path: &std::path::Path,
        cpu_data: ae_texture::CpuTextureData,
    ) -> bool {
        if let Some(&handle) = assets.texture_path_map.get(canonical_path) {
            let path_str = canonical_path.to_string_lossy();
            let new_asset = self.build_gpu_texture_asset(cpu_data, &path_str);
            if let Some(existing) = assets.textures.get_mut(handle) {
                existing.view = new_asset.view;
                existing.sampler = new_asset.sampler;
                existing.bind_group = new_asset.bind_group;
                existing.revision = existing.revision.wrapping_add(1);
                existing.width = new_asset.width;
                existing.height = new_asset.height;
                log::info!(
                    "[HOT-RELOAD] Live updated GPU VRAM for texture: {:?}",
                    canonical_path
                );
                return true;
            }
        }
        false
    }

    /// Uploads BC1/BC3/BC7 block-compressed texture pixel data (`ae_texture::CompressedTextureData`)
    /// directly into a WGPU compressed texture format.
    ///
    /// Achieves 75-80% VRAM bandwidth and memory savings for high-resolution PBR material textures.
    pub fn upload_compressed_texture_data(
        &self,
        assets: &mut crate::asset::AssetManager,
        canonical_path: std::path::PathBuf,
        data: ae_texture::CompressedTextureData,
        original_path: &str,
    ) -> crate::asset::AssetHandle {
        if let Some(&id) = assets.texture_path_map.get(&canonical_path) {
            return id;
        }

        let format = match data.format {
            ae_texture::CompressedTextureFormat::Bc1Unorm => wgpu::TextureFormat::Bc1RgbaUnorm,
            ae_texture::CompressedTextureFormat::Bc1Srgb => wgpu::TextureFormat::Bc1RgbaUnormSrgb,
            ae_texture::CompressedTextureFormat::Bc3Unorm => wgpu::TextureFormat::Bc3RgbaUnorm,
            ae_texture::CompressedTextureFormat::Bc3Srgb => wgpu::TextureFormat::Bc3RgbaUnormSrgb,
            ae_texture::CompressedTextureFormat::Bc7Unorm => wgpu::TextureFormat::Bc7RgbaUnorm,
            ae_texture::CompressedTextureFormat::Bc7Srgb => wgpu::TextureFormat::Bc7RgbaUnormSrgb,
        };

        let texture_size = wgpu::Extent3d {
            width: data.width,
            height: data.height,
            depth_or_array_layers: 1,
        };

        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            size: texture_size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            label: Some(original_path),
            view_formats: &[],
        });

        let blocks_x = data.width.div_ceil(4);
        let blocks_y = data.height.div_ceil(4);
        let bytes_per_row = blocks_x * data.format.block_size();

        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &data.bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(blocks_y),
            },
            texture_size,
        );

        let texture_view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = self.device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 16,
            ..Default::default()
        });

        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            layout: &self.texture_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&texture_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
            label: Some(original_path),
        });

        let source_path_str = canonical_path.to_string_lossy().to_string();
        let handle = assets.textures.insert(TextureAsset {
            view: texture_view,
            sampler,
            bind_group,
            revision: 0,
            source_path: source_path_str,
            width: data.width,
            height: data.height,
        });
        assets.texture_path_map.insert(canonical_path, handle);

        handle
    }

    /// Uploads a pre-cooked [`ae_world::CookedTexture`] (RGBA8, BC7, ASTC 4x4, or ETC2) with its
    /// pre-generated mipmap chain directly to GPU VRAM without runtime decoding overhead.
    pub fn upload_cooked_texture(
        &self,
        assets: &mut crate::asset::AssetManager,
        canonical_path: std::path::PathBuf,
        cooked: ae_world::CookedTexture,
        original_path: &str,
    ) -> crate::asset::AssetHandle {
        if let Some(&id) = assets.texture_path_map.get(&canonical_path)
            && assets.textures.get(id).is_some()
        {
            return id;
        }
        if !cooked.format.is_block_compressed()
            && let Ok(cpu) = ae_texture::cooked_to_cpu_texture(&cooked, original_path)
        {
            return self.upload_cpu_texture_data(assets, canonical_path, cpu, original_path);
        }

        let format = match (cooked.format, cooked.is_srgb) {
            (ae_world::CookedTextureFormat::Bc7, true) => wgpu::TextureFormat::Bc7RgbaUnormSrgb,
            (ae_world::CookedTextureFormat::Bc7, false) => wgpu::TextureFormat::Bc7RgbaUnorm,
            (ae_world::CookedTextureFormat::Astc4x4, srgb) => wgpu::TextureFormat::Astc {
                block: wgpu::AstcBlock::B4x4,
                channel: if srgb {
                    wgpu::AstcChannel::UnormSrgb
                } else {
                    wgpu::AstcChannel::Unorm
                },
            },
            (ae_world::CookedTextureFormat::Etc2, true) => wgpu::TextureFormat::Etc2Rgba8UnormSrgb,
            (ae_world::CookedTextureFormat::Etc2, false) => wgpu::TextureFormat::Etc2Rgba8Unorm,
            (ae_world::CookedTextureFormat::Rgba8Srgb, _) => wgpu::TextureFormat::Rgba8UnormSrgb,
            (ae_world::CookedTextureFormat::Rgba8Unorm, _) => wgpu::TextureFormat::Rgba8Unorm,
        };

        let mip_level_count = cooked.mipmaps.len().max(1) as u32;
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            size: wgpu::Extent3d {
                width: cooked.width,
                height: cooked.height,
                depth_or_array_layers: 1,
            },
            mip_level_count,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            label: Some(original_path),
            view_formats: &[],
        });

        for (level_idx, mip) in cooked.mipmaps.iter().enumerate() {
            let (bytes_per_row, rows_per_image) = if cooked.format.is_block_compressed() {
                (mip.width.div_ceil(4) * 16, mip.height.div_ceil(4))
            } else {
                (mip.width * 4, mip.height)
            };
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: level_idx as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                mip.data.as_bytes(),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: Some(rows_per_image),
                },
                wgpu::Extent3d {
                    width: mip.width,
                    height: mip.height,
                    depth_or_array_layers: 1,
                },
            );
        }

        let texture_view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = self.device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 16,
            ..Default::default()
        });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            layout: &self.texture_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&texture_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
            label: Some(original_path),
        });
        let handle = assets.textures.insert(TextureAsset {
            view: texture_view,
            sampler,
            bind_group,
            revision: 0,
            source_path: original_path.to_string(),
            width: cooked.width,
            height: cooked.height,
        });
        assets.texture_path_map.insert(canonical_path, handle);
        handle
    }

    /// Loads a texture by virtual path from a [`ae_world::VfsProvider`], supporting both
    /// cooked GPU textures (`AECKT001`) and raw image streams.
    pub fn load_texture_from_vfs(
        &self,
        assets: &mut crate::asset::AssetManager,
        vfs: &dyn ae_world::VfsProvider,
        virtual_path: &str,
    ) -> crate::asset::AssetHandle {
        let Ok(clean_path) = ae_world::sanitize_virtual_path(virtual_path) else {
            return crate::asset::AssetHandle::default();
        };
        if let Some(&id) = assets.texture_path_map.get(&clean_path) {
            return id;
        }
        let Ok(bytes) = vfs.read_bytes(virtual_path) else {
            return crate::asset::AssetHandle::default();
        };
        self.upload_texture_bytes_for_path(assets, clean_path, &bytes, virtual_path)
    }

    /// Loads a texture by [`ae_world::AssetGuid`] directly from a [`ae_world::VfsProvider`].
    pub fn load_texture_by_guid_from_vfs(
        &self,
        assets: &mut crate::asset::AssetManager,
        vfs: &dyn ae_world::VfsProvider,
        guid: ae_world::AssetGuid,
        label: &str,
    ) -> crate::asset::AssetHandle {
        let key = std::path::PathBuf::from(format!("guid://{guid}"));
        if let Some(&id) = assets.texture_path_map.get(&key) {
            return id;
        }
        let Ok(bytes) = vfs.read_by_guid(guid) else {
            return crate::asset::AssetHandle::default();
        };
        self.upload_texture_bytes_for_path(assets, key, &bytes, label)
    }

    fn upload_texture_bytes_for_path(
        &self,
        assets: &mut crate::asset::AssetManager,
        key_path: std::path::PathBuf,
        bytes: &[u8],
        label: &str,
    ) -> crate::asset::AssetHandle {
        if bytes.starts_with(&ae_world::COOKED_TEXTURE_MAGIC)
            && let Ok(cooked) = ae_world::CookedTexture::decode(bytes)
        {
            return self.upload_cooked_texture(assets, key_path, cooked, label);
        }
        match ae_texture::parse_texture_bytes(bytes, label, ae_texture::ColorSpace::Srgb) {
            Ok(cpu) => self.upload_cpu_texture_data(assets, key_path, cpu, label),
            Err(e) => {
                log::error!("Failed to decode VFS texture '{label}': {e}");
                crate::asset::AssetHandle::default()
            }
        }
    }

    /// Legacy wrapper for uploading raw `image::RgbaImage` data to the GPU.
    /// Delegates internally to `upload_cpu_texture_data`.
    pub fn upload_texture_data(
        &self,
        assets: &mut crate::asset::AssetManager,
        canonical_path: std::path::PathBuf,
        rgba: image::RgbaImage,
        original_path: &str,
    ) -> crate::asset::AssetHandle {
        let (w, h) = rgba.dimensions();
        let cpu_data = ae_texture::CpuTextureData::new(
            w,
            h,
            rgba.into_raw(),
            ae_texture::ColorSpace::Srgb,
            original_path,
        );
        self.upload_cpu_texture_data(assets, canonical_path, cpu_data, original_path)
    }
}

/// Uploads raw CPU texture data to GPU and returns a `TextureAsset` with bind group.
pub fn upload_raw_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture_bgl: &wgpu::BindGroupLayout,
    cpu_data: &ae_texture::CpuTextureData,
) -> crate::render::TextureAsset {
    let size = wgpu::Extent3d {
        width: cpu_data.width,
        height: cpu_data.height,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Fallback White Texture"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });

    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &cpu_data.bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4 * cpu_data.width),
            rows_per_image: Some(cpu_data.height),
        },
        size,
    );

    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Nearest,
        ..Default::default()
    });

    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        layout: texture_bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&sampler),
            },
        ],
        label: Some("Fallback White Bind Group"),
    });

    crate::render::TextureAsset {
        view,
        sampler,
        bind_group,
        revision: 0,
        source_path: "internal://white_fallback.png".to_string(),
        width: cpu_data.width,
        height: cpu_data.height,
    }
}

/// Maximum edge dimension permitted when uploading uncooked RGBA8 mip chains to the GPU.
///
/// Oversized raw image sheets (e.g. `13248x6368` sprite atlases) automatically start uploading from
/// the first mip level fitting within this bound, keeping normalized `[0, 1]` UVs valid while
/// preventing VRAM exhaustion during scene loads and Play transitions.
pub const MAX_UNCOOKED_TEXTURE_DIM: u32 = 4096;

/// Returns the first mip index in `mipmaps` whose width and height both fit within `max_dim`.
///
/// Falls back to the smallest available mip level when every level exceeds `max_dim`, and returns
/// `0` for empty slices or zero limits so callers never index out of bounds unnecessarily.
#[must_use]
pub fn select_upload_mip_start(mipmaps: &[ae_texture::CpuMipmapLevel], max_dim: u32) -> usize {
    if mipmaps.is_empty() || max_dim == 0 {
        return 0;
    }
    mipmaps
        .iter()
        .position(|m| m.width <= max_dim && m.height <= max_dim)
        .unwrap_or(mipmaps.len() - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mip(width: u32, height: u32) -> ae_texture::CpuMipmapLevel {
        ae_texture::CpuMipmapLevel {
            width,
            height,
            bytes: Vec::new(),
        }
    }

    #[test]
    fn select_upload_mip_start_clamps_oversized_sheets_and_handles_boundaries() {
        assert_eq!(select_upload_mip_start(&[], MAX_UNCOOKED_TEXTURE_DIM), 0);
        let chain = vec![
            mip(13248, 6368),
            mip(6624, 3184),
            mip(3312, 1592),
            mip(1656, 796),
        ];
        assert_eq!(select_upload_mip_start(&chain, 0), 0);
        assert_eq!(select_upload_mip_start(&chain, 4096), 2);
        assert_eq!(select_upload_mip_start(&chain, 2048), 3);
        assert_eq!(select_upload_mip_start(&chain, 64), 3);

        let exact = vec![mip(4096, 4096), mip(2048, 2048)];
        assert_eq!(select_upload_mip_start(&exact, 4096), 0);
    }
}
