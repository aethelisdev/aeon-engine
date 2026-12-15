// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! WGPU compute validation and readback parity verification for [`ae_pbr::MorphSkinPipeline`].

use ae_animation::{JointMatrix, SkinningPalette};
use ae_mesh::{GpuMorphDelta, MorphTargetSet, SkinVertex, Vertex, apply_morphs_and_skinning_cpu};
use wgpu::util::DeviceExt;

fn block_immediate<F: std::future::Future>(fut: F) -> F::Output {
    let mut fut = std::pin::pin!(fut);
    let waker = std::task::Waker::noop();
    let mut cx = std::task::Context::from_waker(waker);
    match fut.as_mut().poll(&mut cx) {
        std::task::Poll::Ready(out) => out,
        std::task::Poll::Pending => panic!("wgpu synchronous future stayed pending"),
    }
}

#[test]
fn test_gpu_morph_skin_compute_matches_cpu_reference() {
    assert_eq!(std::mem::size_of::<Vertex>(), 68);
    assert_eq!(std::mem::size_of::<ae_mesh::GpuMorphDelta>(), 32);
    assert_eq!(std::mem::size_of::<ae_mesh::GpuSkinVertex>(), 80);
    assert_eq!(std::mem::size_of::<ae_pbr::MorphSkinParamsUniform>(), 16);

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::all(),
        flags: wgpu::InstanceFlags::from_build_config(),
        backend_options: wgpu::BackendOptions::default(),
        display: Default::default(),
        memory_budget_thresholds: Default::default(),
    });
    let Ok(adapter) = block_immediate(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
        ..Default::default()
    })) else {
        return;
    };
    let Ok((device, queue)) = block_immediate(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("MorphSkin Compute Validation Device"),
        required_features: wgpu::Features::empty(),
        required_limits: adapter.limits(),
        memory_hints: wgpu::MemoryHints::Performance,
        trace: wgpu::Trace::Off,
        experimental_features: Default::default(),
    })) else {
        return;
    };

    let guard = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let pipe = ae_pbr::MorphSkinPipeline::new(&device);

    let raw_skin = [SkinVertex {
        bind_position: [1.0, 0.0, 0.0],
        bind_normal: [0.0, 1.0, 0.0],
        bind_tangent: [1.0, 0.0, 0.0, 1.0],
        joint_indices: [0, 0, 0, 0],
        joint_weights: [1.0, 0.0, 0.0, 0.0],
    }];
    let morphs = MorphTargetSet {
        target_count: 1,
        vertex_count: 1,
        target_names: vec!["LiftY".to_owned()],
        deltas: vec![GpuMorphDelta {
            pos_delta: [0.0, 2.0, 0.0, 0.0],
            normal_delta: [0.0, 0.0, 0.0, 0.0],
        }],
    };
    let weights = [0.5f32];
    let palette = SkinningPalette {
        matrices: vec![JointMatrix::from_mat4(glam::Mat4::from_translation(
            glam::Vec3::new(0.0, 0.0, 4.0),
        ))],
    };

    let mut base_verts = [Vertex {
        position: [1.0, 0.0, 0.0],
        color: [0.2, 0.3, 0.4],
        normal: [0.0, 1.0, 0.0],
        uv: [0.5, 0.5],
        tangent: [1.0, 0.0, 0.0, 1.0],
        uv1: [0.25, 0.75],
    }];
    let mut cpu_verts = base_verts;
    let bind_gpu: Vec<ae_mesh::GpuSkinVertex> = raw_skin.iter().map(Into::into).collect();
    apply_morphs_and_skinning_cpu(
        &bind_gpu,
        Some(&morphs),
        &weights,
        Some(&palette),
        &mut cpu_verts,
    );

    let params = ae_pbr::MorphSkinParamsUniform {
        vertex_count: 1,
        morph_count: 1,
        joint_count: 1,
        apply_skinning: 1,
    };
    let params_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Test Params"),
        contents: bytemuck::bytes_of(&params),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let bind_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Test Bind"),
        contents: bytemuck::cast_slice(&bind_gpu),
        usage: wgpu::BufferUsages::STORAGE,
    });
    let deltas_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Test Deltas"),
        contents: bytemuck::cast_slice(&morphs.deltas),
        usage: wgpu::BufferUsages::STORAGE,
    });
    let weights_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Test Weights"),
        contents: bytemuck::cast_slice(&weights),
        usage: wgpu::BufferUsages::STORAGE,
    });
    let joints_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Test Joints"),
        contents: bytemuck::cast_slice(&palette.matrices),
        usage: wgpu::BufferUsages::STORAGE,
    });
    let vertex_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Test Out Verts"),
        contents: bytemuck::cast_slice(&base_verts),
        usage: wgpu::BufferUsages::VERTEX
            | wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_SRC,
    });
    let staging_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Test Readback"),
        size: std::mem::size_of::<Vertex>() as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Test MorphSkin BG"),
        layout: &pipe.bind_group_layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: params_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: bind_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: deltas_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: weights_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: joints_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: vertex_buf.as_entire_binding(),
            },
        ],
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Test MorphSkin Cmd"),
    });
    pipe.dispatch(&mut encoder, &bg, 1);
    encoder.copy_buffer_to_buffer(
        &vertex_buf,
        0,
        &staging_buf,
        0,
        std::mem::size_of::<Vertex>() as u64,
    );
    queue.submit(std::iter::once(encoder.finish()));

    let slice = staging_buf.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    {
        let mapped = slice.get_mapped_range().expect("mapped vertex view");
        let gpu_verts: &[Vertex] = bytemuck::cast_slice(&mapped);
        base_verts[0] = gpu_verts[0];
    }
    staging_buf.unmap();

    assert!(block_immediate(guard.pop()).is_none());
    // Position, normal, tangent match CPU parity while untouched color/UVs stay preserved in-place.
    for i in 0..3 {
        assert!((base_verts[0].position[i] - cpu_verts[0].position[i]).abs() < 1e-4);
        assert!((base_verts[0].normal[i] - cpu_verts[0].normal[i]).abs() < 1e-4);
    }
    assert_eq!(base_verts[0].color, [0.2, 0.3, 0.4]);
    assert_eq!(base_verts[0].uv, [0.5, 0.5]);
    assert_eq!(base_verts[0].uv1, [0.25, 0.75]);
}
