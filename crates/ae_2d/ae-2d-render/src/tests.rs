// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use crate::{
    Line2DBatcher, Line2DBlendMode, Line2DDrawDesc, Line2DPipeline, Line2DSamplerMode,
    Line2DUniform, Line2DVertex, Sprite2DPipeline, SpriteBatcher, SpriteInstance, SpriteVertex,
};
use ae_2d_core::SpriteSortKey;

#[test]
fn test_sprite_vertex_layout_alignment() {
    let layout = SpriteVertex::desc();
    assert_eq!(
        layout.array_stride,
        std::mem::size_of::<SpriteVertex>() as u64
    );
    assert_eq!(layout.attributes.len(), 2);
}

#[test]
fn test_sprite_instance_layout_alignment() {
    let layout = SpriteInstance::desc();
    assert_eq!(
        layout.array_stride,
        std::mem::size_of::<SpriteInstance>() as u64
    );
    assert_eq!(layout.step_mode, wgpu::VertexStepMode::Instance);
    assert_eq!(layout.attributes.len(), 7);
    let tile_attr = layout
        .attributes
        .last()
        .expect("tile_repeat attribute present");
    assert_eq!(tile_attr.shader_location, 8);
    assert_eq!(tile_attr.format, wgpu::VertexFormat::Float32x2);
    assert_eq!(tile_attr.offset, 96);
}

#[test]
fn test_sprite_instance_bytemuck_pod() {
    let instance = SpriteInstance {
        model_matrix: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ],
        uv_rect: [0.0, 0.0, 1.0, 1.0],
        tint: [1.0, 1.0, 1.0, 1.0],
        tile_repeat: [3.0, 2.0],
    };

    let bytes = bytemuck::bytes_of(&instance);
    assert_eq!(bytes.len(), std::mem::size_of::<SpriteInstance>());
    assert_eq!(bytes.len(), 104);
}

#[test]
fn test_line2d_vertex_and_uniform_layout_alignment() {
    let layout = Line2DVertex::desc();
    assert_eq!(layout.array_stride, 32);
    assert_eq!(layout.attributes.len(), 4);
    assert_eq!(layout.attributes[0].offset, 0);
    assert_eq!(layout.attributes[0].format, wgpu::VertexFormat::Float32x3);
    assert_eq!(layout.attributes[1].offset, 12);
    assert_eq!(layout.attributes[1].format, wgpu::VertexFormat::Float16x4);
    assert_eq!(layout.attributes[2].offset, 20);
    assert_eq!(layout.attributes[2].format, wgpu::VertexFormat::Float32x2);
    assert_eq!(layout.attributes[3].offset, 28);
    assert_eq!(layout.attributes[3].format, wgpu::VertexFormat::Float16x2);
    assert_eq!(std::mem::size_of::<Line2DUniform>(), 112);

    // Lossless full i32 signed decoding on SpriteSortKey (no i16 saturation).
    let key = SpriteSortKey::from_layer_order_texture(-12, 34, 99);
    assert_eq!(key.layer_and_order(), (-12, 34));
    assert_eq!(key.texture_id(), 99);
    let extremes = SpriteSortKey::from_layer_order_texture(i32::MIN, i32::MAX, 0);
    assert_eq!(extremes.layer_and_order(), (i32::MIN, i32::MAX));
    assert!(
        SpriteSortKey::from_layer_order_texture(-50_000, 0, 0)
            < SpriteSortKey::from_layer_order_texture(-40_000, 0, 0)
    );
}

fn block_immediate<F: std::future::Future>(fut: F) -> F::Output {
    let mut fut = std::pin::pin!(fut);
    let waker = std::task::Waker::noop();
    let mut cx = std::task::Context::from_waker(waker);
    match fut.as_mut().poll(&mut cx) {
        std::task::Poll::Ready(out) => out,
        std::task::Poll::Pending => panic!("wgpu synchronous future stayed pending"),
    }
}

fn try_create_test_device() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_immediate(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .ok()?;
    block_immediate(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("ae-2d-render Faz 6 Test Device"),
        required_features: wgpu::Features::empty(),
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .ok()
}

fn f16_one() -> u16 {
    0x3C00
}

fn solid_sprite_instance(x: f32, tint: [f32; 4]) -> SpriteInstance {
    SpriteInstance {
        model_matrix: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [x, 0.0, 0.0, 1.0],
        ],
        uv_rect: [0.0, 0.0, 1.0, 1.0],
        tint,
        tile_repeat: [1.0, 1.0],
    }
}

fn read_center_row_pixel(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    tex: &wgpu::Texture,
    x: u32,
    y: u32,
) -> [u8; 4] {
    let bytes_per_row = 256u32;
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Readback Buffer"),
        size: bytes_per_row as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: tex,
            mip_level: 0,
            origin: wgpu::Origin3d { x: 0, y, z: 0 },
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(1),
            },
        },
        wgpu::Extent3d {
            width: 64,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(Some(enc.finish()));
    let slice = buf.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let data = slice.get_mapped_range().expect("mapped readback view");
    let off = (x * 4) as usize;
    let px = [data[off], data[off + 1], data[off + 2], data[off + 3]];
    drop(data);
    buf.unmap();
    px
}

#[test]
fn test_line2d_interleaves_between_sprites_on_gpu_with_zero_validation_errors() {
    let Some((device, queue)) = try_create_test_device() else {
        return;
    };
    let error_scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let sprite_pipe = Sprite2DPipeline::new(&device, format, None, 1);
    let mut sprite_batcher = SpriteBatcher::new(&device, &queue, &sprite_pipe);
    let line_pipe = Line2DPipeline::new(&device, format, None, 1);
    let mut line_batcher = Line2DBatcher::new(&device, &queue, &line_pipe);

    let view_proj = cgmath::ortho(-2.0, 2.0, -2.0, 2.0, -10.0, 10.0);
    sprite_batcher.begin_frame();
    sprite_batcher.update_camera(&queue, &view_proj);
    // Red sprite at order 1 (left-center) and blue sprite at order 10 (right-center).
    sprite_batcher.push_instance(
        SpriteSortKey::from_layer_order_texture(0, 1, 0),
        0,
        solid_sprite_instance(-0.25, [1.0, 0.0, 0.0, 1.0]),
    );
    sprite_batcher.push_instance(
        SpriteSortKey::from_layer_order_texture(0, 10, 0),
        0,
        solid_sprite_instance(0.25, [0.0, 0.0, 1.0, 1.0]),
    );
    sprite_batcher.finish_and_upload(&device, &queue);
    assert_eq!(sprite_batcher.batches().len(), 2);

    // Green opaque line quad spanning x=[-1.0, 1.0], y=[-0.2, 0.2] at order 5 (sandwiched!).
    let green_verts = [
        Line2DVertex {
            position: [-1.0, -0.2, 0.0],
            color_hdr_f16: [0, f16_one(), 0, f16_one()],
            uv: [0.0, 0.0],
            sdf_edge: [0, 0],
        },
        Line2DVertex {
            position: [1.0, -0.2, 0.0],
            color_hdr_f16: [0, f16_one(), 0, f16_one()],
            uv: [1.0, 0.0],
            sdf_edge: [0, 0],
        },
        Line2DVertex {
            position: [1.0, 0.2, 0.0],
            color_hdr_f16: [0, f16_one(), 0, f16_one()],
            uv: [1.0, 1.0],
            sdf_edge: [0, 0],
        },
        Line2DVertex {
            position: [-1.0, 0.2, 0.0],
            color_hdr_f16: [0, f16_one(), 0, f16_one()],
            uv: [0.0, 1.0],
            sdf_edge: [0, 0],
        },
    ];
    let green_idx = [0u32, 1, 2, 2, 3, 0];
    line_batcher.begin_frame();
    line_batcher.update_camera(&queue, &view_proj);
    line_batcher.push_line(
        Line2DDrawDesc {
            entity_id: 42,
            sort_key: SpriteSortKey::from_layer_order_texture(0, 5, 0),
            blend_mode: Line2DBlendMode::Opaque,
            sampler_mode: Line2DSamplerMode::ClampUV,
            texture_id: 0,
            texture_revision: 0,
            uniform: Line2DUniform {
                mode_flags: [1.0, 0.0, 0.0, 0.0],
                ..Default::default()
            },
        },
        &green_verts,
        &green_idx,
    );
    // Out-of-bounds index and empty slice should safely clamp/skip without panic.
    line_batcher.push_line(
        Line2DDrawDesc {
            entity_id: 99,
            sort_key: SpriteSortKey::from_layer_order_texture(0, 6, 0),
            blend_mode: Line2DBlendMode::Additive,
            sampler_mode: Line2DSamplerMode::RepeatUClampV,
            texture_id: 0,
            texture_revision: 0,
            uniform: Line2DUniform::default(),
        },
        &[],
        &[0, 1, 2],
    );
    line_batcher.finish_and_upload(&device, &queue, &line_pipe, |_| None);
    assert_eq!(line_batcher.batches().len(), 1);

    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Interleaved2D Target"),
        size: wgpu::Extent3d {
            width: 64,
            height: 64,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Interleaved2D Pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        // Order 1 (red sprite) -> Order 5 (green line) -> Order 10 (blue sprite)
        sprite_batcher.bind_pipeline_and_buffers(&mut pass, &sprite_pipe);
        sprite_batcher.render_batch(&mut pass, 0, |_| None);

        line_batcher.bind_shared_state(&mut pass);
        let mut last_blend = None;
        line_batcher.render_batch(&mut pass, &line_pipe, 0, &mut last_blend);

        sprite_batcher.bind_pipeline_and_buffers(&mut pass, &sprite_pipe);
        sprite_batcher.render_batch(&mut pass, 1, |_| None);
    }
    queue.submit(Some(enc.finish()));

    // Overlap check on center row (y = 32):
    // x = 26 (world x ~= -0.375): inside red sprite & green line, outside blue sprite -> GREEN (line over red!)
    // x = 32 (world x ~= 0.0): inside red, green line, and blue sprite -> BLUE (blue over green line!)
    let over_red = read_center_row_pixel(&device, &queue, &target, 26, 32);
    let over_line = read_center_row_pixel(&device, &queue, &target, 32, 32);
    assert!(
        over_red[1] > 200 && over_red[0] < 20,
        "expected green over red, got {over_red:?}"
    );
    assert!(
        over_line[2] > 200 && over_line[1] < 20,
        "expected blue over green, got {over_line:?}"
    );

    assert!(block_immediate(error_scope.pop()).is_none());
}

fn full_quad_verts(color_f16: [u16; 4], uv_max: [f32; 2]) -> [Line2DVertex; 4] {
    [
        Line2DVertex {
            position: [-2.0, -2.0, 0.0],
            color_hdr_f16: color_f16,
            uv: [0.0, 0.0],
            sdf_edge: [0, 0],
        },
        Line2DVertex {
            position: [2.0, -2.0, 0.0],
            color_hdr_f16: color_f16,
            uv: [uv_max[0], 0.0],
            sdf_edge: [0, 0],
        },
        Line2DVertex {
            position: [2.0, 2.0, 0.0],
            color_hdr_f16: color_f16,
            uv: uv_max,
            sdf_edge: [0, 0],
        },
        Line2DVertex {
            position: [-2.0, 2.0, 0.0],
            color_hdr_f16: color_f16,
            uv: [0.0, uv_max[1]],
            sdf_edge: [0, 0],
        },
    ]
}

fn create_2x1_rg_texture_view(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    left: [u8; 4],
    right: [u8; 4],
) -> wgpu::TextureView {
    let size = wgpu::Extent3d {
        width: 2,
        height: 1,
        depth_or_array_layers: 1,
    };
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Line2D 2x1 Test Texture"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let mut pixels = [0u8; 8];
    pixels[..4].copy_from_slice(&left);
    pixels[4..].copy_from_slice(&right);
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &pixels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(8),
            rows_per_image: Some(1),
        },
        size,
    );
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

fn render_line2d_single_pixel(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    line_pipe: &Line2DPipeline,
    line_batcher: &Line2DBatcher,
    clear: wgpu::Color,
) -> [u8; 4] {
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Line2D Mode Test Target"),
        size: wgpu::Extent3d {
            width: 64,
            height: 64,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Line2D Mode Pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(clear),
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        line_batcher.render(&mut pass, line_pipe);
    }
    queue.submit(Some(enc.finish()));
    read_center_row_pixel(device, queue, &target, 32, 32)
}

#[test]
fn test_line2d_all_blend_modes_premul_uv_scroll_and_cache_lifecycle() {
    let Some((device, queue)) = try_create_test_device() else {
        return;
    };
    let error_scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let line_pipe = Line2DPipeline::new(&device, format, None, 1);
    let mut batcher = Line2DBatcher::new(&device, &queue, &line_pipe);
    let view_proj = cgmath::ortho(-2.0, 2.0, -2.0, 2.0, -10.0, 10.0);
    let quad_idx = [0u32, 1, 2, 2, 3, 0];

    let one = f16_one();
    let half = 0x3800u16; // 0.5 in IEEE-754 binary16
    let bg_clear = wgpu::Color {
        r: 0.2,
        g: 0.0,
        b: 0.0,
        a: 0.5,
    };

    // 1. Cutout: alpha below threshold discards leaving clear color unchanged.
    batcher.begin_frame();
    batcher.update_camera(&queue, &view_proj);
    batcher.push_line(
        Line2DDrawDesc {
            entity_id: 1,
            sort_key: SpriteSortKey::from_layer_order_texture(0, 0, 0),
            blend_mode: Line2DBlendMode::Cutout,
            sampler_mode: Line2DSamplerMode::ClampUV,
            texture_id: 0,
            texture_revision: 0,
            uniform: Line2DUniform {
                render_params: [0.0, 1.0, 1.0, 0.8],
                mode_flags: [1.0, 1.0, 0.0, 0.0],
                ..Default::default()
            },
        },
        &full_quad_verts([0, one, 0, half], [1.0, 1.0]),
        &quad_idx,
    );
    batcher.finish_and_upload(&device, &queue, &line_pipe, |_| None);
    let cutout_px = render_line2d_single_pixel(&device, &queue, &line_pipe, &batcher, bg_clear);
    assert!(
        cutout_px[0] > 40 && cutout_px[1] < 10,
        "cutout discard failed: {cutout_px:?}"
    );

    // 2. Alpha: vertex alpha = 0 fades emissive cleanly down to 0 (no bright box).
    batcher.begin_frame();
    batcher.push_line(
        Line2DDrawDesc {
            entity_id: 1,
            sort_key: SpriteSortKey::from_layer_order_texture(0, 0, 0),
            blend_mode: Line2DBlendMode::Alpha,
            sampler_mode: Line2DSamplerMode::ClampUV,
            texture_id: 0,
            texture_revision: 0,
            uniform: Line2DUniform {
                render_params: [0.0, 1.0, 3.0, 0.5],
                mode_flags: [0.0, 0.0, 0.0, 0.0],
                ..Default::default()
            },
        },
        &full_quad_verts([0, one, 0, 0], [1.0, 1.0]),
        &quad_idx,
    );
    batcher.finish_and_upload(&device, &queue, &line_pipe, |_| None);
    let alpha_tail = render_line2d_single_pixel(&device, &queue, &line_pipe, &batcher, bg_clear);
    assert!(
        alpha_tail[1] < 10,
        "alpha tail emissive leak: {alpha_tail:?}"
    );

    // 3. Premultiplied: vertex alpha = 0 preserves pure additive HDR/LDR glow.
    batcher.begin_frame();
    batcher.push_line(
        Line2DDrawDesc {
            entity_id: 1,
            sort_key: SpriteSortKey::from_layer_order_texture(0, 0, 0),
            blend_mode: Line2DBlendMode::Premultiplied,
            sampler_mode: Line2DSamplerMode::ClampUV,
            texture_id: 0,
            texture_revision: 0,
            uniform: Line2DUniform {
                render_params: [0.0, 1.0, 1.0, 0.5],
                mode_flags: [0.0, 0.0, 1.0, 0.0],
                ..Default::default()
            },
        },
        &full_quad_verts([0, one, 0, 0], [1.0, 1.0]),
        &quad_idx,
    );
    batcher.finish_and_upload(&device, &queue, &line_pipe, |_| None);
    let premul_px = render_line2d_single_pixel(&device, &queue, &line_pipe, &batcher, bg_clear);
    assert!(
        premul_px[1] > 230 && premul_px[0] > 40,
        "premul glow failed: {premul_px:?}"
    );

    // 4. Premultiplied + tex_is_premul = 1 avoids double multiplication (half red stays ~128).
    let premul_tex =
        create_2x1_rg_texture_view(&device, &queue, [128, 0, 0, 128], [128, 0, 0, 128]);
    let premul_desc = Line2DDrawDesc {
        entity_id: 2,
        sort_key: SpriteSortKey::from_layer_order_texture(0, 0, 77),
        blend_mode: Line2DBlendMode::Premultiplied,
        sampler_mode: Line2DSamplerMode::ClampUV,
        texture_id: 77,
        texture_revision: 1,
        uniform: Line2DUniform {
            render_params: [0.0, 1.0, 1.0, 0.5],
            mode_flags: [0.0, 0.0, 1.0, 1.0],
            ..Default::default()
        },
    };
    batcher.begin_frame();
    batcher.push_line(
        premul_desc,
        &full_quad_verts([one, one, one, one], [1.0, 1.0]),
        &quad_idx,
    );
    batcher.finish_and_upload(&device, &queue, &line_pipe, |id| {
        (id == 77).then_some(&premul_tex)
    });
    let no_double_premul = render_line2d_single_pixel(
        &device,
        &queue,
        &line_pipe,
        &batcher,
        wgpu::Color::TRANSPARENT,
    );
    assert!(
        (no_double_premul[0] as i32 - 128).abs() <= 10,
        "double premul detected: {no_double_premul:?}"
    );

    // 5. Additive preserves destination alpha (0.5 -> ~128) matching 3D line_blend_state.
    batcher.begin_frame();
    batcher.push_line(
        Line2DDrawDesc {
            entity_id: 3,
            sort_key: SpriteSortKey::from_layer_order_texture(0, 0, 0),
            blend_mode: Line2DBlendMode::Additive,
            sampler_mode: Line2DSamplerMode::ClampUV,
            texture_id: 0,
            texture_revision: 0,
            uniform: Line2DUniform {
                render_params: [0.0, 1.0, 1.0, 0.5],
                mode_flags: [0.0, 0.0, 0.0, 0.0],
                ..Default::default()
            },
        },
        &full_quad_verts([0, 0, one, one], [1.0, 1.0]),
        &quad_idx,
    );
    batcher.finish_and_upload(&device, &queue, &line_pipe, |_| None);
    let add_px = render_line2d_single_pixel(&device, &queue, &line_pipe, &batcher, bg_clear);
    assert!(
        add_px[2] > 230 && add_px[0] > 40 && (add_px[3] as i32 - 128).abs() <= 5,
        "additive alpha preservation failed: {add_px:?}"
    );

    // 6. RepeatUClampV + texture_scale + uv_scroll flips left (red) to right (blue) texel.
    let stripe_tex =
        create_2x1_rg_texture_view(&device, &queue, [255, 0, 0, 255], [0, 0, 255, 255]);
    let scroll_desc = Line2DDrawDesc {
        entity_id: 4,
        sort_key: SpriteSortKey::from_layer_order_texture(0, 0, 88),
        blend_mode: Line2DBlendMode::Opaque,
        sampler_mode: Line2DSamplerMode::RepeatUClampV,
        texture_id: 88,
        texture_revision: 1,
        uniform: Line2DUniform {
            uv_transform: [1.0, 1.0, 0.5, 0.0],
            render_params: [1.0, 1.0, 1.0, 0.5],
            mode_flags: [1.0, 0.0, 0.0, 0.0],
            ..Default::default()
        },
    };
    batcher.begin_frame();
    batcher.push_line(
        scroll_desc,
        &full_quad_verts([one, one, one, one], [0.5, 1.0]),
        &quad_idx,
    );
    batcher.finish_and_upload(&device, &queue, &line_pipe, |id| {
        (id == 88).then_some(&stripe_tex)
    });
    assert_eq!(batcher.last_uniform_writes(), 1);
    let scroll_px = render_line2d_single_pixel(&device, &queue, &line_pipe, &batcher, bg_clear);
    assert!(
        scroll_px[2] > 200 && scroll_px[0] < 40,
        "uv_scroll repeat failed: {scroll_px:?}"
    );

    // 7. Identical uniform skips queue.write_buffer (0 writes); duplicate entity_id gets distinct
    // slot; idle grace retains then evicts after MAX_IDLE_FRAMES.
    batcher.begin_frame();
    batcher.push_line(
        scroll_desc,
        &full_quad_verts([one, one, one, one], [0.5, 1.0]),
        &quad_idx,
    );
    batcher.finish_and_upload(&device, &queue, &line_pipe, |id| {
        (id == 88).then_some(&stripe_tex)
    });
    assert_eq!(batcher.last_uniform_writes(), 0);

    let before_dup = batcher.cached_uniform_count();
    batcher.begin_frame();
    batcher.push_line(
        scroll_desc,
        &full_quad_verts([one, one, one, one], [0.5, 1.0]),
        &quad_idx,
    );
    batcher.push_line(
        scroll_desc,
        &full_quad_verts([one, one, one, one], [0.5, 1.0]),
        &quad_idx,
    );
    batcher.finish_and_upload(&device, &queue, &line_pipe, |id| {
        (id == 88).then_some(&stripe_tex)
    });
    assert_eq!(batcher.cached_uniform_count(), before_dup + 1);

    batcher.begin_frame();
    batcher.finish_and_upload(&device, &queue, &line_pipe, |_| None);
    assert!(batcher.cached_uniform_count() > 0);
    for _ in 0..=Line2DBatcher::MAX_IDLE_FRAMES {
        batcher.begin_frame();
        batcher.finish_and_upload(&device, &queue, &line_pipe, |_| None);
    }
    assert_eq!(batcher.cached_uniform_count(), 0);

    assert!(block_immediate(error_scope.pop()).is_none());
}
