// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.
use ae_mesh::{
    CUBE_VERTICES, GRID_QUAD_VERTICES, QUAD_VERTICES, VERTICES, generate_capsule,
    generate_cylinder, generate_sphere, generate_torus,
};
use wgpu::util::DeviceExt;

/// Encapsulates static geometry buffers and dynamic instance chunks to decouple them from the main RenderState.
pub struct GeometrySystem {
    /// Vertex buffer for flat debug triangles.
    pub vertex_buffer: wgpu::Buffer,
    /// Vertex buffer for unit cubes.
    pub cube_vertex_buffer: wgpu::Buffer,
    /// Vertex buffer for infinite ground grid.
    pub grid_vertex_buffer: wgpu::Buffer,
    /// Vertex buffer for billboard quads.
    pub quad_vertex_buffer: wgpu::Buffer,
    /// Vertex buffer for parametric spheres.
    pub sphere_vertex_buffer: wgpu::Buffer,
    /// Vertex buffer for parametric cylinders.
    pub cylinder_vertex_buffer: wgpu::Buffer,
    /// Vertex buffer for parametric capsules.
    pub capsule_vertex_buffer: wgpu::Buffer,
    /// Vertex buffer for parametric toruses.
    pub torus_vertex_buffer: wgpu::Buffer,
    /// Number of vertices in the triangle/pyramid model.
    pub triangle_num_vertices: u32,
    /// Number of vertices in the sphere model.
    pub sphere_num_vertices: u32,
    /// Number of vertices in the cylinder model.
    pub cylinder_num_vertices: u32,
    /// Number of vertices in the capsule model.
    pub capsule_num_vertices: u32,
    /// Number of vertices in the torus model.
    pub torus_num_vertices: u32,
    /// Dynamic GPU buffer containing instance data for all drawn models.
    pub instance_buffer: wgpu::Buffer,
    /// Dynamic GPU buffer containing per-instance `material_palette` indices (`@location(12)`).
    pub instance_material_buffer: wgpu::Buffer,
    /// Capacity of the active instance buffers in element count.
    pub instance_buffer_capacity: usize,
}

fn create_instance_buffers(
    device: &wgpu::Device,
    capacity: usize,
    tag: &str,
) -> (wgpu::Buffer, wgpu::Buffer) {
    let instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(tag),
        size: (capacity * std::mem::size_of::<ae_pbr::Instance>()) as wgpu::BufferAddress,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let instance_material_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Instance Material Index Buffer"),
        size: (capacity * ae_pbr::INSTANCE_MATERIAL_INDEX_SIZE) as wgpu::BufferAddress,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    (instance_buffer, instance_material_buffer)
}

impl GeometrySystem {
    /// Creates all static vertex buffers and an initial dynamic instance buffer (25k capacity).
    pub fn new(device: &wgpu::Device) -> Self {
        let triangle_num_vertices = VERTICES.len() as u32;
        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Vertex Buffer"),
            contents: bytemuck::cast_slice(VERTICES),
            usage: wgpu::BufferUsages::VERTEX,
        });

        let cube_vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Cube Buffer"),
            contents: bytemuck::cast_slice(CUBE_VERTICES),
            usage: wgpu::BufferUsages::VERTEX,
        });

        let grid_vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Grid Buffer"),
            contents: bytemuck::cast_slice(GRID_QUAD_VERTICES),
            usage: wgpu::BufferUsages::VERTEX,
        });

        let quad_vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Quad Buffer"),
            contents: bytemuck::cast_slice(QUAD_VERTICES),
            usage: wgpu::BufferUsages::VERTEX,
        });

        // Generate parametric shapes
        let sphere_vertices = generate_sphere(20, 20);
        let sphere_num_vertices = sphere_vertices.len() as u32;
        let sphere_vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Sphere Buffer"),
            contents: bytemuck::cast_slice(&sphere_vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });

        let cylinder_vertices = generate_cylinder(24);
        let cylinder_num_vertices = cylinder_vertices.len() as u32;
        let cylinder_vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Cylinder Buffer"),
            contents: bytemuck::cast_slice(&cylinder_vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });

        let capsule_vertices = generate_capsule(24, 12);
        let capsule_num_vertices = capsule_vertices.len() as u32;
        let capsule_vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Capsule Buffer"),
            contents: bytemuck::cast_slice(&capsule_vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });

        let torus_vertices = generate_torus(24, 16);
        let torus_num_vertices = torus_vertices.len() as u32;
        let torus_vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Torus Buffer"),
            contents: bytemuck::cast_slice(&torus_vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });

        let instance_buffer_capacity = 25000;
        let (instance_buffer, instance_material_buffer) =
            create_instance_buffers(device, instance_buffer_capacity, "Instance Buffer");

        Self {
            vertex_buffer,
            cube_vertex_buffer,
            grid_vertex_buffer,
            quad_vertex_buffer,
            sphere_vertex_buffer,
            cylinder_vertex_buffer,
            capsule_vertex_buffer,
            torus_vertex_buffer,
            triangle_num_vertices,
            sphere_num_vertices,
            cylinder_num_vertices,
            capsule_num_vertices,
            torus_num_vertices,
            instance_buffer,
            instance_material_buffer,
            instance_buffer_capacity,
        }
    }

    /// Binds vertex buffer slot `1` (instance transform/color stream) and slot `2` (per-instance
    /// material palette index stream) sliced from `instance_offset`.
    #[inline]
    pub fn bind_instance_streams<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        instance_offset: usize,
    ) {
        let inst_bytes = (instance_offset * ae_pbr::INSTANCE_SIZE) as u64;
        let mat_bytes = (instance_offset * ae_pbr::INSTANCE_MATERIAL_INDEX_SIZE) as u64;
        pass.set_vertex_buffer(1, self.instance_buffer.slice(inst_bytes..));
        pass.set_vertex_buffer(2, self.instance_material_buffer.slice(mat_bytes..));
    }

    /// Writes transform instances and per-instance material palette indices to the GPU buffers,
    /// auto-scaling capacity when needed.
    ///
    /// # Memory Leak Prevention (WGPU Buffer Allocation Lifecycle)
    /// Overwriting buffer handles directly causes old buffers to linger inside WGPU's internal
    /// resource registry until a GC sweep. Calling `.destroy()` before allocating new buffers
    /// frees VRAM immediately during rapid scene scaling (100k+ instances).
    pub fn update_instances_with_materials(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        all_instances: &[ae_pbr::Instance],
        all_materials: &[ae_pbr::InstanceMaterialIndex],
    ) {
        if all_instances.is_empty() {
            return;
        }

        let required_len = all_instances.len().max(all_materials.len());
        if required_len > self.instance_buffer_capacity {
            self.instance_buffer_capacity = required_len.next_power_of_two();
            self.instance_buffer.destroy();
            self.instance_material_buffer.destroy();
            let (inst_buf, mat_buf) = create_instance_buffers(
                device,
                self.instance_buffer_capacity,
                "Instance Buffer (Resized Up)",
            );
            self.instance_buffer = inst_buf;
            self.instance_material_buffer = mat_buf;
            log::info!(
                "Upscaled GeometrySystem instance buffers to {} elements",
                self.instance_buffer_capacity
            );
        } else if self.instance_buffer_capacity > 50000
            && required_len < self.instance_buffer_capacity / 4
        {
            let target_capacity = required_len.next_power_of_two().max(25000);
            if target_capacity < self.instance_buffer_capacity {
                self.instance_buffer_capacity = target_capacity;
                self.instance_buffer.destroy();
                self.instance_material_buffer.destroy();
                let (inst_buf, mat_buf) = create_instance_buffers(
                    device,
                    self.instance_buffer_capacity,
                    "Instance Buffer (Shrunken Down)",
                );
                self.instance_buffer = inst_buf;
                self.instance_material_buffer = mat_buf;
                log::info!(
                    "Shrunk GeometrySystem instance buffers to {} elements",
                    self.instance_buffer_capacity
                );
            }
        }

        queue.write_buffer(
            &self.instance_buffer,
            0,
            bytemuck::cast_slice(all_instances),
        );
        if !all_materials.is_empty() {
            queue.write_buffer(
                &self.instance_material_buffer,
                0,
                bytemuck::cast_slice(all_materials),
            );
        }
    }
}
