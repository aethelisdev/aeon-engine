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

    // Negative/boundary round-trip on SpriteSortKey signed decoding.
    let key = SpriteSortKey::from_layer_order_texture(-12, 34, 99);
    assert_eq!(key.layer_and_order(), (-12, 34));
    assert_eq!(key.texture_id(), 99);
    let clamped = SpriteSortKey::from_layer_order_texture(i32::MIN, i32::MAX, 0);
    assert_eq!(
        clamped.layer_and_order(),
        (i16::MIN as i32, i16::MAX as i32)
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
        solid_sprite_instance(-0.25, [1.0, 0.0, 0.0, 1.0]),
    );
    sprite_batcher.push_instance(
        SpriteSortKey::from_layer_order_texture(0, 10, 0),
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
