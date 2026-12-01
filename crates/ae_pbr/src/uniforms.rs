// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU uniform buffer and bind-group manager for camera, lighting, PBR config, sky, and materials.

use crate::config::PbrGlobalConfigUniform;
use crate::ibl::ReflectionProbeUniform;
use crate::material::create_material_bind_group_layout;
use ae_light::{EnvironmentLightConfig, LightUniform, SkyUniform, evaluate_environment};
use wgpu::util::DeviceExt;

/// Owned fallback texture views, probe buffer, and samplers bound into `@group(1)` alongside scene lighting
/// until IBL (Stage 3) and GTAO/SSR (Stage 5) replace them with live render targets.
struct EnvironmentFallbackBindings {
    ibl_irradiance_view: wgpu::TextureView,
    ibl_prefiltered_view: wgpu::TextureView,
    ibl_brdf_lut_view: wgpu::TextureView,
    ibl_sampler: wgpu::Sampler,
    gtao_view: wgpu::TextureView,
    ssr_view: wgpu::TextureView,
    screen_sampler: wgpu::Sampler,
    sky_lut_fallback_view: wgpu::TextureView,
    sky_lut_sampler: wgpu::Sampler,
    sky_trans_sampler: wgpu::Sampler,
    global_probe_buffer: wgpu::Buffer,
}

impl EnvironmentFallbackBindings {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let black_cube =
            create_1x1_cube_view(device, queue, "IBL Fallback Black Cube", [0, 0, 0, 255]);
        let black_cube_prefilter =
            create_1x1_cube_view(device, queue, "IBL Fallback Prefilter Cube", [0, 0, 0, 255]);
        let brdf_lut = create_1x1_2d_view(device, queue, "IBL Fallback BRDF LUT", [255, 0, 0, 255]);
        let gtao = create_1x1_2d_view(device, queue, "GTAO Fallback White", [255, 255, 255, 255]);
        let ssr = create_1x1_2d_view(device, queue, "SSR Fallback Transparent", [0, 0, 0, 0]);
        let sky_lut_fallback_view = create_1x1_2d_view(
            device,
            queue,
            "Sky LUT Fallback White",
            [255, 255, 255, 255],
        );

        let ibl_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("IBL Linear Clamp Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let screen_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Screen Space Linear Clamp Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        // Sky-View LUT wraps azimuthally (`U = Repeat`) while clamping zenith/nadir (`V = ClampToEdge`).
        let sky_lut_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Sky-View LUT Wrap-U Clamp-V Sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        let sky_trans_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Atmosphere Transmittance Clamp Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        let global_probe_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Global Sky ReflectionProbe Buffer"),
            contents: bytemuck::bytes_of(&ReflectionProbeUniform::global_sky()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        Self {
            ibl_irradiance_view: black_cube,
            ibl_prefiltered_view: black_cube_prefilter,
            ibl_brdf_lut_view: brdf_lut,
            ibl_sampler,
            gtao_view: gtao,
            ssr_view: ssr,
            screen_sampler,
            sky_lut_fallback_view,
            sky_lut_sampler,
            sky_trans_sampler,
            global_probe_buffer,
        }
    }
}

fn create_1x1_2d_view(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    rgba: [u8; 4],
) -> wgpu::TextureView {
    let tex = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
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
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &rgba,
    );
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

fn create_1x1_cube_view(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    rgba: [u8; 4],
) -> wgpu::TextureView {
    let mut cube_bytes = [0u8; 24];
    for face in cube_bytes.as_chunks_mut::<4>().0 {
        face.copy_from_slice(&rgba);
    }
    let tex = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 6,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &cube_bytes,
    );
    tex.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::Cube),
        ..Default::default()
    })
}

/// Central GPU uniform manager owning camera, global PBR config, scene light, procedural sky,
/// PBR material layout, and single-texture sprite layouts.
pub struct SceneUniforms {
    pub camera_bind_group: wgpu::BindGroup,
    pub camera_buffer: wgpu::Buffer,
    pub camera_bind_group_layout: wgpu::BindGroupLayout,
    pub camera_uniform: ae_camera::CameraUniform,

    pub pbr_config_buffer: wgpu::Buffer,
    pub pbr_config_uniform: PbrGlobalConfigUniform,

    pub light_bind_group: wgpu::BindGroup,
    pub light_buffer: wgpu::Buffer,
    pub light_bind_group_layout: wgpu::BindGroupLayout,
    pub light_uniform: LightUniform,

    pub material_bind_group_layout: wgpu::BindGroupLayout,
    pub texture_bind_group_layout: wgpu::BindGroupLayout,

    pub sky_bind_group: wgpu::BindGroup,
    pub sky_buffer: wgpu::Buffer,
    pub sky_bind_group_layout: wgpu::BindGroupLayout,
    pub sky_uniform: SkyUniform,
    pub start_time: std::time::Instant,
    _env_fallbacks: EnvironmentFallbackBindings,
}

fn create_sky_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let lut_tex = |binding: u32| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            multisampled: false,
            view_dimension: wgpu::TextureViewDimension::D2,
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
        },
        count: None,
    };
    let sampler_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("sky_bind_group_layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            lut_tex(1),
            lut_tex(2),
            sampler_entry(3),
            sampler_entry(4),
        ],
    })
}

fn assemble_sky_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sky_buffer: &wgpu::Buffer,
    transmittance_view: &wgpu::TextureView,
    sky_view: &wgpu::TextureView,
    env: &EnvironmentFallbackBindings,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("sky_bind_group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: sky_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(transmittance_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(sky_view),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::Sampler(&env.sky_lut_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::Sampler(&env.sky_trans_sampler),
            },
        ],
    })
}

fn create_camera_group(
    device: &wgpu::Device,
    camera_uniform: &ae_camera::CameraUniform,
    pbr_config: &PbrGlobalConfigUniform,
) -> (
    wgpu::Buffer,
    wgpu::Buffer,
    wgpu::BindGroupLayout,
    wgpu::BindGroup,
) {
    let camera_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Camera Buffer"),
        contents: bytemuck::bytes_of(camera_uniform),
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    });
    let pbr_config_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("PBR Global Config Buffer"),
        contents: bytemuck::bytes_of(pbr_config),
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    });
    let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("camera_bind_group_layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    });
    let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("camera_bind_group"),
        layout: &bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: pbr_config_buffer.as_entire_binding(),
            },
        ],
    });
    (camera_buffer, pbr_config_buffer, bgl, bg)
}

fn create_light_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let sampled_tex =
        |binding: u32, dimension: wgpu::TextureViewDimension| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                multisampled: false,
                view_dimension: dimension,
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
            },
            count: None,
        };
    let filtering_sampler = |binding: u32| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    };

    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("light_bind_group_layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            sampled_tex(1, wgpu::TextureViewDimension::Cube),
            sampled_tex(2, wgpu::TextureViewDimension::Cube),
            sampled_tex(3, wgpu::TextureViewDimension::D2),
            filtering_sampler(4),
            sampled_tex(5, wgpu::TextureViewDimension::D2),
            sampled_tex(6, wgpu::TextureViewDimension::D2),
            filtering_sampler(7),
            wgpu::BindGroupLayoutEntry {
                binding: 8,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}

struct LightBindGroupResources<'a> {
    light_buffer: &'a wgpu::Buffer,
    irradiance_view: &'a wgpu::TextureView,
    prefiltered_view: &'a wgpu::TextureView,
    brdf_lut_view: &'a wgpu::TextureView,
    probe_buffer: &'a wgpu::Buffer,
    env: &'a EnvironmentFallbackBindings,
}

fn assemble_light_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    res: &LightBindGroupResources<'_>,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("light_bind_group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: res.light_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(res.irradiance_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(res.prefiltered_view),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(res.brdf_lut_view),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::Sampler(&res.env.ibl_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::TextureView(&res.env.gtao_view),
            },
            wgpu::BindGroupEntry {
                binding: 6,
                resource: wgpu::BindingResource::TextureView(&res.env.ssr_view),
            },
            wgpu::BindGroupEntry {
                binding: 7,
                resource: wgpu::BindingResource::Sampler(&res.env.screen_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 8,
                resource: res.probe_buffer.as_entire_binding(),
            },
        ],
    })
}

fn build_light_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    light_buffer: &wgpu::Buffer,
    env: &EnvironmentFallbackBindings,
) -> wgpu::BindGroup {
    assemble_light_bind_group(
        device,
        layout,
        &LightBindGroupResources {
            light_buffer,
            irradiance_view: &env.ibl_irradiance_view,
            prefiltered_view: &env.ibl_prefiltered_view,
            brdf_lut_view: &env.ibl_brdf_lut_view,
            probe_buffer: &env.global_probe_buffer,
            env,
        },
    )
}

impl SceneUniforms {
    /// Initializes GPU uniform buffers and bind group layouts for camera, PBR config,
    /// lighting/IBL, sky, multi-map PBR materials, and single-texture sprites.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, camera: &ae_camera::Camera) -> Self {
        let mut camera_uniform = ae_camera::CameraUniform::new();
        camera_uniform.update_view_proj(camera);
        let pbr_config_uniform = PbrGlobalConfigUniform::default();
        let (camera_buffer, pbr_config_buffer, camera_bind_group_layout, camera_bind_group) =
            create_camera_group(device, &camera_uniform, &pbr_config_uniform);

        let light_uniform = LightUniform::default();
        let light_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Light Buffer"),
            contents: bytemuck::bytes_of(&light_uniform),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let light_bind_group_layout = create_light_bind_group_layout(device);
        let env_fallbacks = EnvironmentFallbackBindings::new(device, queue);
        let light_bind_group = build_light_bind_group(
            device,
            &light_bind_group_layout,
            &light_buffer,
            &env_fallbacks,
        );

        let material_bind_group_layout = create_material_bind_group_layout(device);
        let texture_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            multisampled: false,
                            view_dimension: wgpu::TextureViewDimension::D2,
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
                label: Some("texture_bind_group_layout"),
            });

        let sky_uniform = SkyUniform::default();
        let sky_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Sky Buffer"),
            contents: bytemuck::bytes_of(&sky_uniform),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let sky_bind_group_layout = create_sky_bind_group_layout(device);
        let sky_bind_group = assemble_sky_bind_group(
            device,
            &sky_bind_group_layout,
            &sky_buffer,
            &env_fallbacks.sky_lut_fallback_view,
            &env_fallbacks.sky_lut_fallback_view,
            &env_fallbacks,
        );

        Self {
            camera_bind_group,
            camera_buffer,
            camera_bind_group_layout,
            camera_uniform,
            pbr_config_buffer,
            pbr_config_uniform,
            light_bind_group,
            light_buffer,
            light_bind_group_layout,
            light_uniform,
            material_bind_group_layout,
            texture_bind_group_layout,
            sky_bind_group,
            sky_buffer,
            sky_bind_group_layout,
            sky_uniform,
            start_time: std::time::Instant::now(),
            _env_fallbacks: env_fallbacks,
        }
    }

    /// Updates and uploads the camera view-projection uniform buffer.
    pub fn update(&mut self, queue: &wgpu::Queue, camera: &ae_camera::Camera) {
        self.camera_uniform.update_view_proj(camera);
        queue.write_buffer(
            &self.camera_buffer,
            0,
            bytemuck::cast_slice(&[self.camera_uniform]),
        );
    }

    /// Uploads updated global PBR quality tier and feature flags when changed.
    pub fn update_pbr_config(&mut self, queue: &wgpu::Queue, config: PbrGlobalConfigUniform) {
        if self.pbr_config_uniform == config {
            return;
        }
        self.pbr_config_uniform = config;
        queue.write_buffer(
            &self.pbr_config_buffer,
            0,
            bytemuck::cast_slice(&[self.pbr_config_uniform]),
        );
    }

    /// Replaces `@group(1)` sky atmosphere LUT texture views with live baked Transmittance & Sky-View LUTs.
    pub fn set_sky_luts(
        &mut self,
        device: &wgpu::Device,
        transmittance_view: &wgpu::TextureView,
        sky_view: &wgpu::TextureView,
    ) {
        self.sky_bind_group = assemble_sky_bind_group(
            device,
            &self.sky_bind_group_layout,
            &self.sky_buffer,
            transmittance_view,
            sky_view,
            &self._env_fallbacks,
        );
    }

    /// Replaces global `@group(1)` IBL texture views with live Split-Sum cubemaps and BRDF LUT.
    pub fn set_global_ibl(
        &mut self,
        device: &wgpu::Device,
        irradiance_view: &wgpu::TextureView,
        prefiltered_view: &wgpu::TextureView,
        brdf_lut_view: &wgpu::TextureView,
    ) {
        self.light_bind_group = assemble_light_bind_group(
            device,
            &self.light_bind_group_layout,
            &LightBindGroupResources {
                light_buffer: &self.light_buffer,
                irradiance_view,
                prefiltered_view,
                brdf_lut_view,
                probe_buffer: &self._env_fallbacks.global_probe_buffer,
                env: &self._env_fallbacks,
            },
        );
    }

    /// Creates a localized `@group(1)` bind group overriding IBL cubemaps and parallax volume
    /// bounds for a captured [`ae_plugin_api::ReflectionProbe`].
    #[must_use]
    pub fn create_probe_light_bind_group(
        &self,
        device: &wgpu::Device,
        irradiance_view: &wgpu::TextureView,
        prefiltered_view: &wgpu::TextureView,
        brdf_lut_view: &wgpu::TextureView,
        probe_buffer: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        assemble_light_bind_group(
            device,
            &self.light_bind_group_layout,
            &LightBindGroupResources {
                light_buffer: &self.light_buffer,
                irradiance_view,
                prefiltered_view,
                brdf_lut_view,
                probe_buffer,
                env: &self._env_fallbacks,
            },
        )
    }

    /// Creates a `@group(0)` camera bind group for an auxiliary camera buffer (such as a probe face
    /// capture view) paired with the live global PBR config uniform buffer.
    #[must_use]
    pub fn create_camera_bind_group(
        &self,
        device: &wgpu::Device,
        camera_buffer: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Auxiliary Camera BindGroup"),
            layout: &self.camera_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: camera_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.pbr_config_buffer.as_entire_binding(),
                },
            ],
        })
    }

    /// Synchronizes procedural sky, directional light, and dynamic point lights into GPU uniforms.
    pub fn update_environment(
        &mut self,
        queue: &wgpu::Queue,
        config: &EnvironmentLightConfig,
        scene_lights: &LightUniform,
    ) {
        let eval = evaluate_environment(
            config,
            self.start_time.elapsed().as_secs_f32(),
            self.light_uniform.grid_scale,
        );
        self.sky_uniform = eval.sky;
        self.light_uniform = eval.light;
        self.light_uniform.point_light_count = scene_lights.point_light_count;
        self.light_uniform.point_lights = scene_lights.point_lights;

        queue.write_buffer(
            &self.sky_buffer,
            0,
            bytemuck::cast_slice(&[self.sky_uniform]),
        );
        queue.write_buffer(
            &self.light_buffer,
            0,
            bytemuck::cast_slice(&[self.light_uniform]),
        );
    }
}