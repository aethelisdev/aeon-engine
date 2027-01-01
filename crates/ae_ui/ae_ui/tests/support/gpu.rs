// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared headless `wgpu` device and offscreen RGBA8 readback harness reused across `ae_ui`
//! GPU integration test suites.

use std::sync::{Mutex, MutexGuard, OnceLock, mpsc};

struct SharedGpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
}

static GPU_SERIAL: Mutex<()> = Mutex::new(());
static SHARED_GPU: OnceLock<Option<SharedGpu>> = OnceLock::new();

pub struct HeadlessGpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    _serial: MutexGuard<'static, ()>,
}

fn init_shared_gpu() -> Option<SharedGpu> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::all(),
        flags: wgpu::InstanceFlags::from_build_config(),
        backend_options: wgpu::BackendOptions::default(),
        display: Default::default(),
        memory_budget_thresholds: Default::default(),
    });
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
        ..Default::default()
    }))
    .or_else(|_| {
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: true,
            ..Default::default()
        }))
    })
    .ok()?;
    let desired_ts =
        wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS;
    let required_features = adapter.features() & desired_ts;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("ae_ui_shared_test_device"),
        required_features,
        required_limits: adapter.limits(),
        memory_hints: wgpu::MemoryHints::Performance,
        trace: wgpu::Trace::Off,
        experimental_features: Default::default(),
    }))
    .ok()?;
    Some(SharedGpu { device, queue })
}

pub fn try_create_headless_gpu() -> Option<HeadlessGpu> {
    // Serialize headless GPU test access and reuse one device per test binary to avoid
    // concurrent software-driver init/teardown races (e.g. DX12 WARP / WGL access violations).
    let serial = GPU_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let shared = SHARED_GPU.get_or_init(init_shared_gpu).as_ref()?;
    Some(HeadlessGpu {
        device: shared.device.clone(),
        queue: shared.queue.clone(),
        _serial: serial,
    })
}

pub struct OffscreenTarget {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub width: u32,
    pub height: u32,
}

impl OffscreenTarget {
    pub fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        Self::new_with_format(device, width, height, wgpu::TextureFormat::Rgba8Unorm)
    }

    pub fn new_with_format(
        device: &wgpu::Device,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
    ) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ae_ui_shared_offscreen_target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Self {
            texture,
            view,
            width,
            height,
        }
    }

    pub fn read_pixels(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Vec<u8> {
        self.read_raw_bytes(device, queue, 4)
    }

    pub fn read_raw_bytes(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bytes_per_pixel: u32,
    ) -> Vec<u8> {
        let unpadded = self.width * bytes_per_pixel;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded = unpadded.div_ceil(align) * align;
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ae_ui_shared_readback"),
            size: (padded * self.height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(Some(encoder.finish()));

        let slice = staging.slice(..);
        let (tx, rx) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        assert!(rx.recv().is_ok_and(|r| r.is_ok()));

        let mapped = slice.get_mapped_range().expect("mapped staging buffer");
        let mut pixels = vec![0_u8; (self.width * self.height * bytes_per_pixel) as usize];
        for row in 0..self.height as usize {
            let s = row * (padded as usize);
            let d = row * (unpadded as usize);
            pixels[d..d + (unpadded as usize)].copy_from_slice(&mapped[s..s + (unpadded as usize)]);
        }
        drop(mapped);
        staging.unmap();
        pixels
    }
}

pub fn pixel_at(pixels: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let idx = ((y * width + x) * 4) as usize;
    [
        pixels[idx],
        pixels[idx + 1],
        pixels[idx + 2],
        pixels[idx + 3],
    ]
}
