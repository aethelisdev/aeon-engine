// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared 3D/2D rendering state, scene extraction, and camera/spatial coordination host.
//!
//! Eliminates duplicated `extract_render_scene`, light synchronization, 2D overlay assembly,
//! and resize logic between the editor host and standalone runtime executable.

#[cfg(feature = "2d")]
use ae_2d::{
    ActiveDimensionMode, Grid2DOverlay, Prepare2DFrameParams, Sprite2DOverlay, Sprite2DSystem,
    configure_2d_camera,
};
use ae_camera::Camera;
use ae_core::Resources;
use ae_core::events::DynamicEventBus;
use ae_core::modules::EngineModule;
use ae_ecs::{Entity, World};
use ae_light::{Light, LightUniform};
use ae_plugin_api::{Position, SceneEnvironmentSettings, VisibleEntities};
use ae_renderer::asset::AssetManager;
use ae_renderer::render::RenderState;
use ae_renderer::render::gpu_scene::GpuSceneSyncParams;
use ae_renderer::render::types::{RenderScene, RenderSceneExtractParams, RenderSceneScratch};
use ae_transform::{
    HierarchyTransformScratch, SpatialGrid, clear_non_physics_transform_dirty_with_scratch,
    update_hierarchy_transforms_with_scratch,
};
use std::collections::{HashMap, HashSet};

/// Input parameters for [`RenderHost::prepare_scene`].
pub struct PrepareSceneParams<'a> {
    /// Active ECS world holding entity transforms, lights, and visual components.
    pub world: &'a mut World,
    /// Shared engine resources map updated with active visible entity IDs.
    pub resources: &'a mut Resources,
    /// Dynamic event bus checked for 2D/3D render disable flags.
    pub event_bus: &'a DynamicEventBus,
    /// Active editor selection handles highlighted with selection tint and silhouette outlines.
    pub selected_entities: &'a HashSet<Entity>,
    /// Primary active selected entity rendered with primary highlight weight, if any.
    pub primary_selected: Option<Entity>,
    /// Whether active physics owns `TransformDirty` clearing boundaries this frame.
    pub physics_active: bool,
    /// Whether triangle wireframe shading is enabled, forcing direct CPU scene extraction.
    pub wireframe_enabled: bool,
}

/// Cohesive GPU device/pipeline, asset storage, camera, spatial culling grid, and 2D sprite host.
pub struct RenderHost {
    /// Core WGPU surface, swapchain, and 3D PBR/post-process renderer.
    pub render_state: RenderState,
    /// Loaded 3D models, textures, shaders, and path-deduplicated caches.
    pub asset_manager: AssetManager,
    /// Active viewport or gameplay camera.
    pub camera: Camera,
    /// Lazy-synced spatial grid accelerating 3D frustum/distance culling (`None` in 2D).
    pub spatial_grid: Option<SpatialGrid>,
    spatial_grid_cell_size: f32,
    /// Dimension isolation mode (`Mode2D` vs `Mode3D`).
    #[cfg(feature = "2d")]
    pub dimension_mode: ActiveDimensionMode,
    /// Optional 2D instanced sprite renderer pair allocated exclusively in `Mode2D`.
    #[cfg(feature = "2d")]
    pub sprite_2d: Option<Sprite2DSystem>,
    /// Latest sanitized environment snapshot applied by the active scene.
    pub active_environment: SceneEnvironmentSettings,
    /// Pre-allocated scene extraction output recycled across frames without reallocating `Vec`s.
    pub reusable_scene: RenderScene,
    scene_scratch: RenderSceneScratch,
    transform_scratch: HierarchyTransformScratch,
}

/// Prepared per-frame mode flags and CPU scene-prep timings ready for [`RenderState::render`].
///
/// The extracted geometry buffers reside in [`RenderHost::reusable_scene`].
pub struct PreparedRenderScene {
    /// Whether `dimension_mode` is currently 2D.
    pub is_2d: bool,
    /// Whether the active render module (`Render2D` or `Render`) is enabled.
    pub render_enabled: bool,
    /// Hierarchy transform propagation duration in milliseconds.
    pub transforms_ms: f32,
    /// Incremental `SpatialGrid` synchronization duration in milliseconds.
    pub spatial_grid_ms: f32,
    /// ECS scene extraction, frustum culling, and bucket sorting duration in milliseconds.
    pub scene_extract_ms: f32,
}

/// Options configuring 2D sprite, skinned mesh, ribbon line, and optional Edit-mode grid preparation.
#[cfg(feature = "2d")]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Prepare2DOverlayOptions {
    /// Whether active 2D rendering is enabled (`EngineModule::Render2D`).
    pub render_enabled: bool,
    /// Whether the active viewport is in 2D mode.
    pub is_2d: bool,
    /// Optional Edit-mode snap grid spacing; `None` omits the 2D XY grid overlay.
    pub grid_scale: Option<f32>,
    /// Frame delta time in seconds accumulated for GPU `uv_scroll` animation.
    pub delta_time: f32,
    /// Active 2D viewport height in physical pixels for `ScreenPixels` and `min_screen_width_px`.
    pub viewport_height_px: u32,
}

#[cfg(feature = "2d")]
impl Prepare2DOverlayOptions {
    /// Constructs runtime/player options with no Edit-mode snap grid overlay.
    #[inline]
    #[must_use]
    pub const fn without_grid(
        render_enabled: bool,
        is_2d: bool,
        delta_time: f32,
        viewport_height_px: u32,
    ) -> Self {
        Self {
            render_enabled,
            is_2d,
            grid_scale: None,
            delta_time,
            viewport_height_px,
        }
    }
}

/// Prepares both the interleaved 2D overlay and optional analytical XY viewport grid when enabled.
///
/// Taking `sprite_2d` separately keeps the mutable borrow disjoint from `render_state`, `camera`,
/// and `asset_manager` during [`RenderState::render`].
#[cfg(feature = "2d")]
#[must_use]
pub fn prepare_2d_overlays_with_grid<'a>(
    sprite_2d: Option<&'a mut Sprite2DSystem>,
    render_state: &RenderState,
    world: &World,
    camera: &Camera,
    asset_manager: &'a AssetManager,
    options: Prepare2DOverlayOptions,
) -> Option<(Sprite2DOverlay<'a>, Option<Grid2DOverlay<'a>>)> {
    (options.render_enabled && options.is_2d)
        .then_some(())
        .and_then(|()| {
            sprite_2d.map(|sprite_sys| {
                sprite_sys.prepare_overlays_with_params(
                    &render_state.device,
                    &render_state.queue,
                    world,
                    camera,
                    &asset_manager.textures,
                    Prepare2DFrameParams {
                        grid_scale: options.grid_scale,
                        delta_time: options.delta_time,
                        viewport_height_px: options.viewport_height_px,
                    },
                )
            })
        })
}

/// Prepares the interleaved 2D sprite/mesh/line overlay when `options.render_enabled && options.is_2d`.
///
/// Taking `sprite_2d` separately keeps the mutable borrow disjoint from `render_state`, `camera`,
/// and `asset_manager` during [`RenderState::render`].
#[cfg(feature = "2d")]
#[must_use]
pub fn prepare_2d_overlay<'a>(
    sprite_2d: Option<&'a mut Sprite2DSystem>,
    render_state: &RenderState,
    world: &World,
    camera: &Camera,
    asset_manager: &'a AssetManager,
    options: Prepare2DOverlayOptions,
) -> Option<Sprite2DOverlay<'a>> {
    prepare_2d_overlays_with_grid(
        sprite_2d,
        render_state,
        world,
        camera,
        asset_manager,
        Prepare2DOverlayOptions {
            grid_scale: None,
            ..options
        },
    )
    .map(|(sprites, _)| sprites)
}

impl RenderHost {
    /// Assembles a [`RenderHost`] from pre-initialized GPU and asset components, automatically
    /// provisioning [`Sprite2DSystem`] and configuring the 2D orthographic camera in 2D mode.
    #[cfg(feature = "2d")]
    #[must_use]
    pub fn new(
        render_state: RenderState,
        asset_manager: AssetManager,
        mut camera: Camera,
        cell_size: f32,
        dimension_mode: ActiveDimensionMode,
    ) -> Self {
        let sprite_2d = (dimension_mode == ActiveDimensionMode::Mode2D).then(|| {
            configure_2d_camera(&mut camera);
            Sprite2DSystem::new(
                &render_state.device,
                &render_state.queue,
                render_state.config.format,
            )
        });
        let cell_size = cell_size.max(128.0);
        let spatial_grid =
            (dimension_mode == ActiveDimensionMode::Mode3D).then(|| SpatialGrid::new(cell_size));
        Self {
            render_state,
            asset_manager,
            camera,
            spatial_grid,
            spatial_grid_cell_size: cell_size,
            dimension_mode,
            sprite_2d,
            active_environment: SceneEnvironmentSettings::default(),
            reusable_scene: RenderScene::default(),
            scene_scratch: RenderSceneScratch::default(),
            transform_scratch: HierarchyTransformScratch::default(),
        }
    }

    /// Assembles a 3D-only [`RenderHost`] when the `2d` feature is disabled.
    #[cfg(not(feature = "2d"))]
    #[must_use]
    pub fn new(
        render_state: RenderState,
        asset_manager: AssetManager,
        camera: Camera,
        cell_size: f32,
    ) -> Self {
        let cell_size = cell_size.max(128.0);
        Self {
            render_state,
            asset_manager,
            camera,
            spatial_grid: Some(SpatialGrid::new(cell_size)),
            spatial_grid_cell_size: cell_size,
            active_environment: SceneEnvironmentSettings::default(),
            reusable_scene: RenderScene::default(),
            scene_scratch: RenderSceneScratch::default(),
            transform_scratch: HierarchyTransformScratch::default(),
        }
    }

    /// Lazily initializes and returns the 3D [`SpatialGrid`] when switching into 3D workflows.
    #[inline]
    pub fn ensure_spatial_grid(&mut self) -> &mut SpatialGrid {
        let cell_size = self.spatial_grid_cell_size;
        self.spatial_grid
            .get_or_insert_with(|| SpatialGrid::new(cell_size))
    }

    /// Returns `true` if `dimension_mode` is 2D.
    #[inline]
    #[must_use]
    pub fn is_2d(&self) -> bool {
        #[cfg(feature = "2d")]
        {
            self.dimension_mode.is_2d()
        }
        #[cfg(not(feature = "2d"))]
        {
            false
        }
    }

    /// Queries [`DynamicEventBus`] for whether the active dimension's render module is enabled.
    #[inline]
    #[must_use]
    pub fn is_render_enabled(&self, event_bus: &DynamicEventBus) -> bool {
        if self.is_2d() {
            event_bus.is_module_enabled(EngineModule::Render2D)
        } else {
            event_bus.is_module_enabled(EngineModule::Render)
        }
    }

    /// Rebuilds 2D sprite pipelines when swapchain/MSAA settings change.
    pub fn rebuild_sprite_2d(&mut self) {
        #[cfg(feature = "2d")]
        if let Some(ref mut sprite_sys) = self.sprite_2d {
            sprite_sys.rebuild(
                &self.render_state.device,
                &self.render_state.queue,
                self.render_state.config.format,
            );
        }
    }

    /// Switches rendering between `Mode2D` and `Mode3D`, lazily provisioning/releasing
    /// dimension-specific GPU subsystems and resetting camera projection defaults cleanly.
    ///
    /// Returns `true` when the active dimension changed.
    pub fn set_dimension_mode(&mut self, is_2d: bool, cell_size: f32) -> bool {
        let prev_cell_size = self.spatial_grid_cell_size;
        if cell_size.is_finite() && cell_size > 0.0 {
            self.spatial_grid_cell_size = cell_size.max(128.0);
        }
        let changed = self.is_2d() != is_2d;
        #[cfg(feature = "2d")]
        if is_2d {
            self.dimension_mode = ActiveDimensionMode::Mode2D;
            if self.sprite_2d.is_none() {
                self.sprite_2d = Some(Sprite2DSystem::new(
                    &self.render_state.device,
                    &self.render_state.queue,
                    self.render_state.config.format,
                ));
            }
            if changed {
                configure_2d_camera(&mut self.camera);
                self.spatial_grid = None;
                self.render_state.release_3d();
                self.reusable_scene.clear_for_reuse(&mut self.scene_scratch);
            }
            return changed;
        }
        #[cfg(feature = "2d")]
        {
            self.dimension_mode = ActiveDimensionMode::Mode3D;
        }
        if changed {
            if matches!(self.camera.mode, ae_camera::ProjectionMode::Orthographic) {
                self.camera.mode = ae_camera::ProjectionMode::Perspective;
            }
            self.camera.position = cgmath::Point3::new(0.0, 5.0, 12.0);
            self.camera.target = cgmath::Point3::new(0.0, 0.0, 0.0);
            self.camera.yaw = cgmath::Rad(-std::f32::consts::FRAC_PI_2);
            self.camera.pitch = cgmath::Rad(-0.35);
            self.camera.znear = 0.1;
            self.camera.zfar = 10_000.0;
            self.render_state.ensure_3d(&self.camera);
            self.spatial_grid = Some(SpatialGrid::new(self.spatial_grid_cell_size));
            self.reusable_scene.clear_for_reuse(&mut self.scene_scratch);
        } else if (self.spatial_grid_cell_size - prev_cell_size).abs() > 1e-3 {
            self.spatial_grid = Some(SpatialGrid::new(self.spatial_grid_cell_size));
        }
        changed
    }

    /// Returns the spatial grid cell size configured for the active world.
    #[inline]
    #[must_use]
    pub const fn spatial_grid_cell_size(&self) -> f32 {
        self.spatial_grid_cell_size
    }

    /// Synchronizes sanitized active-scene atmosphere, lighting, fog, and post-processing settings
    /// onto [`RenderHost::active_environment`] and [`RenderState::graphics_settings`].
    ///
    /// Uses `ae_light::atmosphere::sun_direction_from_angles` conventions (`sun_direction` points
    /// **towards** the sun, `yaw = x.atan2(z)`) and leaves `environment_color` (sky/clear tint)
    /// separate from `fog_color`.
    pub fn apply_scene_environment(&mut self, env: &SceneEnvironmentSettings) {
        let clean = env.sanitized();
        let gs = &mut self.render_state.graphics_settings;
        gs.exposure = clean.exposure;
        gs.bloom_enabled = clean.bloom_enabled;
        gs.bloom_intensity = clean.bloom_intensity;
        gs.fog_enabled = clean.fog_enabled;
        gs.fog_distance = clean.fog_end.max(1.0);
        let dir = clean.sun_direction;
        gs.sun_pitch = dir[1].clamp(-1.0, 1.0).asin();
        gs.sun_yaw = dir[0].atan2(dir[2]);
        self.active_environment = clean;
    }

    /// Drops the bound swapchain surface during mobile lifecycle suspension (`Suspended`).
    pub fn suspend_surface(&mut self) {
        self.render_state.suspend_surface();
    }

    /// Recreates the swapchain surface from a resumed window target and updates camera aspect.
    ///
    /// # Errors
    /// Returns an error string if the GPU backend fails to rebind the window surface.
    pub fn recreate_surface(
        &mut self,
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        self.render_state.recreate_surface(target, width, height)?;
        if width > 0 && height > 0 {
            self.camera.aspect = width as f32 / height as f32;
        }
        Ok(())
    }

    /// Returns `true` while an active swapchain surface is bound to the renderer.
    #[inline]
    #[must_use]
    pub fn has_surface(&self) -> bool {
        self.render_state.has_surface()
    }

    /// Updates swapchain size and perspective aspect ratio for physical `(width, height)`.
    ///
    /// When an offscreen viewport render target is active, `camera.aspect` stays owned by
    /// [`Self::sync_camera_aspect_to_viewport`] so resizing the main window cannot skew the viewport.
    pub fn resize_dimensions(&mut self, width: u32, height: u32) {
        self.render_state.resize_dimensions(width, height);
        if width > 0 && height > 0 && self.render_state.viewport_texture.is_none() {
            self.camera.aspect = width as f32 / height as f32;
        }
    }

    /// Synchronizes camera aspect ratio with [`RenderState::last_viewport_rect`] after rendering.
    pub fn sync_camera_aspect_to_viewport(&mut self) {
        let vp_rect = self.render_state.last_viewport_rect;
        let vp_w = vp_rect.max_x - vp_rect.min_x;
        let vp_h = vp_rect.max_y - vp_rect.min_y;
        if vp_w > 0.0 && vp_h > 0.0 {
            self.camera.aspect = vp_w / vp_h;
        }
    }

    /// Syncs spatial grid, hierarchy transforms, light positions, extracts [`RenderScene`]
    /// (skipping indirect-eligible archetype scans when GPU compute culling is active),
    /// and updates [`VisibleEntities`] without retaining any long-lived borrow on `self`.
    pub fn prepare_scene(&mut self, params: PrepareSceneParams<'_>) -> PreparedRenderScene {
        let PrepareSceneParams {
            world,
            resources,
            event_bus,
            selected_entities,
            primary_selected,
            physics_active,
            wireframe_enabled,
        } = params;
        let is_2d = self.is_2d();
        let render_enabled = self.is_render_enabled(event_bus);

        let t_transform = std::time::Instant::now();
        update_hierarchy_transforms_with_scratch(world, &mut self.transform_scratch);
        let transforms_ms = t_transform.elapsed().as_secs_f32() * 1000.0;

        let t_grid = std::time::Instant::now();
        if render_enabled && !is_2d {
            let cell_size = self.spatial_grid_cell_size;
            self.spatial_grid
                .get_or_insert_with(|| SpatialGrid::new(cell_size))
                .sync_with_physics_active(world, physics_active);
        }
        let spatial_grid_ms = t_grid.elapsed().as_secs_f32() * 1000.0;

        let t_extract = std::time::Instant::now();
        if render_enabled && !is_2d {
            self.render_state.ensure_3d(&self.camera);
            if let (Some(r3d), Some(spatial_grid)) =
                (&mut self.render_state.r3d, self.spatial_grid.as_ref())
            {
                r3d.gpu_scene.sync_delta(&GpuSceneSyncParams {
                    world,
                    asset_manager: &self.asset_manager,
                    selected_entities,
                    active_entity: primary_selected,
                    spatial_grid,
                    extra_dirty_entities: self.transform_scratch.propagated_entities(),
                });
                r3d.gpu_scene.tracker.clear_visual_dirty(world);
            }
        }
        let rev_before_clear = world.structural_revision();
        clear_non_physics_transform_dirty_with_scratch(world, &mut self.transform_scratch);
        if render_enabled && !is_2d && world.structural_revision() != rev_before_clear {
            self.render_state
                .acknowledge_marker_cleanup_if_3d(world.structural_revision());
        }

        if render_enabled
            && !is_2d
            && let Some(spatial_grid) = self.spatial_grid.as_ref()
        {
            for (pos, light) in world.query_mut::<(&Position, &mut Light)>() {
                light.position = [pos.x, pos.y, pos.z];
            }
            let extract_params = RenderSceneExtractParams {
                world,
                camera: &self.camera,
                asset_manager: &self.asset_manager,
                selected_entities,
                active_entity: primary_selected,
                spatial_grid,
            };
            if self.render_state.can_use_gpu_indirect(wireframe_enabled)
                && let Some(ref r3d) = self.render_state.r3d
            {
                self.reusable_scene.extract_non_indirect_with_scratch(
                    &extract_params,
                    r3d.gpu_scene.tracker.non_indirect_entities(),
                    r3d.gpu_scene.tracker.reflection_probes(),
                    &mut self.scene_scratch,
                );
            } else {
                self.reusable_scene
                    .extract_into_with_scratch(&extract_params, &mut self.scene_scratch);
            }
        } else {
            self.reusable_scene.clear_for_reuse(&mut self.scene_scratch);
        }

        if render_enabled {
            if let Some(vis) = resources.get_mut::<VisibleEntities>() {
                vis.entities.clear();
                vis.entities
                    .extend_from_slice(&self.reusable_scene.visible_entities);
            } else {
                resources.insert(VisibleEntities {
                    entities: self.reusable_scene.visible_entities.clone(),
                });
            }
        }
        let scene_extract_ms = t_extract.elapsed().as_secs_f32() * 1000.0;

        PreparedRenderScene {
            is_2d,
            render_enabled,
            transforms_ms,
            spatial_grid_ms,
            scene_extract_ms,
        }
    }
}

/// Constructs an empty [`RenderScene`] for disabled-render or pure 2D frames.
#[must_use]
pub fn empty_render_scene() -> RenderScene {
    RenderScene {
        light_uniform: LightUniform::default(),
        triangle_instances: Vec::new(),
        cube_instances: Vec::new(),
        sphere_instances: Vec::new(),
        cylinder_instances: Vec::new(),
        capsule_instances: Vec::new(),
        torus_instances: Vec::new(),
        transparent_objs: Vec::new(),
        model_instance_data: HashMap::new(),
        selected_primitive_instances: Vec::new(),
        selected_model_instances: Vec::new(),
        material_overrides: Vec::new(),
        reflection_probes: Vec::new(),
        lines: Vec::new(),
        visible_entities: Vec::new(),
        culled_entities_count: 0,
    }
}
