// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared WGPU buffer growth, dynamic uniform upload, bind-group creation, and depth/stencil
//! attachment helpers eliminating boilerplate across `unified_renderer` sub-hosts.

use std::num::NonZeroU64;

use bytemuck::{Pod, cast_slice};

use crate::unified_renderer::pipeline::create_gpu_buffer;

/// Creates a binding-0 uniform [`wgpu::BindGroup`] sized to `min_binding_size`.
pub(crate) fn create_sized_uniform_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    buffer: &wgpu::Buffer,
    struct_bytes: usize,
    label: &str,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer,
                offset: 0,
                size: NonZeroU64::new(struct_bytes as u64),
            }),
        }],
    })
}

/// Grows `buffer` to the next power of two when needed and uploads `items`.
pub(crate) fn upload_dynamic_slice<T: Pod>(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    buffer: &mut wgpu::Buffer,
    capacity_bytes: &mut u64,
    items: &[T],
    usage: wgpu::BufferUsages,
    label: &str,
) {
    if items.is_empty() {
        return;
    }
    let bytes = cast_slice::<T, u8>(items);
    let required = bytes.len() as u64;
    if required > *capacity_bytes {
        *capacity_bytes = required.next_power_of_two();
        *buffer = create_gpu_buffer(device, label, *capacity_bytes, usage);
    }
    queue.write_buffer(buffer, 0, bytes);
}

/// Packs `items` into `staging` aligned to `stride`, reallocating `buffer` + `bind_group` on growth.
pub(crate) struct UniformTableTarget<'a> {
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub layout: &'a wgpu::BindGroupLayout,
    pub buffer: &'a mut wgpu::Buffer,
    pub capacity_bytes: &'a mut u64,
    pub bind_group: &'a mut wgpu::BindGroup,
    pub staging: &'a mut Vec<u8>,
    pub stride: u32,
    pub buf_label: &'a str,
    pub bg_label: &'a str,
}

/// Uploads a slice of aligned dynamic uniform structs into a GPU uniform table.
pub(crate) fn upload_uniform_table<T: Pod>(target: UniformTableTarget<'_>, items: &[T]) {
    if items.is_empty() {
        return;
    }
    let stride = target.stride as usize;
    let total_bytes = items.len() * stride;
    target.staging.resize(total_bytes, 0);
    for (idx, item) in items.iter().enumerate() {
        let src = bytemuck::bytes_of(item);
        let start = idx * stride;
        if let Some(slot) = target.staging.get_mut(start..start + src.len()) {
            slot.copy_from_slice(src);
        }
    }
    let required = total_bytes as u64;
    if required > *target.capacity_bytes {
        *target.capacity_bytes = required.next_power_of_two();
        *target.buffer = create_gpu_buffer(
            target.device,
            target.buf_label,
            *target.capacity_bytes,
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        );
        *target.bind_group = create_sized_uniform_bind_group(
            target.device,
            target.layout,
            target.buffer,
            std::mem::size_of::<T>(),
            target.bg_label,
        );
    }
    target
        .queue
        .write_buffer(target.buffer, 0, target.staging.as_slice());
}

/// Constructs a render-pass depth/stencil attachment for either `Depth24PlusStencil8` or `Depth32Float`.
pub(crate) fn build_depth_stencil_attachment<'a>(
    use_stencil: bool,
    clear_stencil: bool,
    stencil_view: Option<&'a wgpu::TextureView>,
    use_depth: bool,
    depth_view: Option<&'a wgpu::TextureView>,
) -> Option<wgpu::RenderPassDepthStencilAttachment<'a>> {
    if use_stencil {
        return stencil_view.map(|view| wgpu::RenderPassDepthStencilAttachment {
            view,
            depth_ops: Some(wgpu::Operations {
                load: if clear_stencil {
                    wgpu::LoadOp::Clear(1.0)
                } else {
                    wgpu::LoadOp::Load
                },
                store: wgpu::StoreOp::Store,
            }),
            stencil_ops: Some(wgpu::Operations {
                load: if clear_stencil {
                    wgpu::LoadOp::Clear(0)
                } else {
                    wgpu::LoadOp::Load
                },
                store: wgpu::StoreOp::Store,
            }),
        });
    }
    if use_depth {
        return depth_view.map(|view| wgpu::RenderPassDepthStencilAttachment {
            view,
            depth_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: wgpu::StoreOp::Store,
            }),
            stencil_ops: None,
        });
    }
    None
}
