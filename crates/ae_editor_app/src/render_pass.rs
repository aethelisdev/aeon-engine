// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Editor studio render pass combining shared [`ae_app::RenderHost`] scene extraction with
//! editor-only gizmos, collider wireframes, icon billboards, telemetry snapshots, and Iris UI.

use crate::session::EditorSession;
use ae_core::modules::EngineMode;
use cgmath::InnerSpace;

impl EditorSession {
    /// Executes the full editor frame render pass: applies graphics/MSAA rebuilds, prepares
    /// shared 3D/2D scene extraction via [`RenderHost::prepare_frame`], prepares editor gizmo
    /// overlays, updates UI telemetry, and renders both viewport and Iris UI workbench.
    pub fn render(&mut self) -> Result<(), ae_renderer::render::RenderError> {
        self.window.profiler.begin_render();
        let live_size = self.window.window.inner_size();
        if live_size.width > 0
            && live_size.height > 0
            && (live_size.width != self.render.render_state.size.width
                || live_size.height != self.render.render_state.size.height)
        {
            self.render
                .resize_dimensions(live_size.width, live_size.height);
            self.window.profiler.skip_next_pacing_sample();
        }

        let effective_delta = if self.render.render_state.graphics_settings.fps_limit
            == ae_renderer::graphics_settings::FpsLimit::Uncapped
        {
            (self.core.time.delta_time - self.render.render_state.last_present_wait_secs)
                .max(0.0001)
        } else {
            self.core.time.delta_time.max(0.0001)
        };
        let fps = if self.core.time.delta_time > 0.0 {
            1.0 / effective_delta
        } else {
            0.0
        };

        self.sync_gizmo_orientation();
        if let Some(new_msaa) = self.render.render_state.apply_settings_changes() {
            let is_2d = self.render.is_2d();
            let (debug_format, debug_depth, debug_msaa) = if is_2d {
                (self.render.render_state.config.format, None, 1)
            } else {
                (
                    self.render.render_state.scene_format(),
                    Some(wgpu::TextureFormat::Depth32Float),
                    new_msaa,
                )
            };
            let overlay_msaa = self.render.render_state.editor_overlay_msaa_samples();
            self.gizmos.rebuild_for_msaa(
                &self.render.render_state.device,
                self.render.render_state.config.format,
                overlay_msaa,
                debug_format,
                debug_depth,
                debug_msaa,
            );
            self.render.rebuild_sprite_2d();
            self.window.profiler.skip_next_pacing_sample();
        }

        static EMPTY_SET: std::sync::OnceLock<std::collections::HashSet<ae_ecs::Entity>> =
            std::sync::OnceLock::new();
        let empty_set = EMPTY_SET.get_or_init(std::collections::HashSet::new);
        let (selected_set, active_ent) = if self.window.mode == EngineMode::Edit {
            (
                &self.editor.selected_entities_set,
                self.editor.primary_selected(),
            )
        } else {
            (empty_set, None)
        };
        let physics_active =
            self.window.mode == EngineMode::Play && !self.sim.is_simulation_paused();
        self.sim.pump_anim_preloader(&mut self.render);
        let prepared = self.render.prepare_scene(ae_app::PrepareSceneParams {
            world: &mut self.core.world,
            resources: &mut self.core.resources,
            event_bus: &self.core.event_bus,
            selected_entities: selected_set,
            primary_selected: active_ent,
            physics_active,
            wireframe_enabled: self.editor.wireframe_enabled,
        });
        self.window.profiler.render_prep.transforms_ms = prepared.transforms_ms;
        self.window.profiler.render_prep.spatial_grid_ms = prepared.spatial_grid_ms;
        self.window.profiler.render_prep.scene_extract_ms = prepared.scene_extract_ms;
        if !self.sim.physics_sync_dirty {
            let rev_before = self.core.world.structural_revision();
            ae_transform::clear_transform_dirty(&mut self.core.world);
            if self.core.world.structural_revision() != rev_before {
                self.render
                    .render_state
                    .acknowledge_marker_cleanup_if_3d(self.core.world.structural_revision());
            }
        }
        let is_2d = prepared.is_2d;
        let render_enabled = prepared.render_enabled;
        let (debug_format, debug_depth, debug_msaa) = if is_2d {
            (self.render.render_state.config.format, None, 1)
        } else {
            (
                self.render.render_state.scene_format(),
                Some(wgpu::TextureFormat::Depth32Float),
                self.render.render_state.scene_msaa_samples(),
            )
        };
        self.gizmos.ensure_debug_format(
            &self.render.render_state.device,
            debug_format,
            debug_depth,
            debug_msaa,
        );

        let has_gizmo_overlay = self.prepare_edit_gizmo_overlay(render_enabled, is_2d);
        if render_enabled {
            let include_colliders = self.window.mode == EngineMode::Edit;
            let (origin_pos, origin_rot) = self.primary_selected_pose();
            if let (Some(g3d), debug_lines) = self.gizmos.split_3d_and_lines_mut() {
                let clip_preview = if include_colliders && g3d.root_motion_preview {
                    g3d.root_motion_clip.as_ref()
                } else {
                    None
                };
                crate::render_pass_root_motion::populate_dynamic_debug_and_root_motion_lines(
                    self.sim.script_debug_lines(),
                    crate::render_pass_root_motion::RootMotionPreviewParams {
                        clip: clip_preview,
                        origin_pos,
                        origin_rot_xyzw: origin_rot,
                        scrub_norm: g3d.root_motion_scrub_norm,
                    },
                    &mut g3d.root_motion_trail_scratch,
                    &mut g3d.root_motion_warp_scratch,
                    debug_lines,
                );
            } else {
                self.gizmos.debug_lines_scratch.clear();
                self.gizmos
                    .debug_lines_scratch
                    .extend_from_slice(self.sim.script_debug_lines());
            }
            if is_2d {
                self.populate_2d_physics_debug_and_handles(include_colliders);
            }
            self.populate_line_edit_overlay(include_colliders);
            self.gizmos.debug.collect_lines_with_scripts(
                ae_gizmos_render::DebugCollectParams {
                    device: &self.render.render_state.device,
                    queue: &self.render.render_state.queue,
                    world: &self.core.world,
                    asset_manager: &self.render.asset_manager,
                    view_proj: self.render.camera.build_view_projection_matrix(),
                    selected_entities: &self.editor.selected_entities[..],
                    show_all_colliders: self.editor.show_all_colliders,
                },
                include_colliders && !is_2d,
                &self.gizmos.debug_lines_scratch,
            );
            if include_colliders && let Some(g3d) = self.gizmos.as_3d_mut() {
                let vp_rect = self.render.render_state.last_viewport_rect;
                let (vp_w, vp_h) = (
                    (vp_rect.max_x - vp_rect.min_x).max(1.0),
                    (vp_rect.max_y - vp_rect.min_y).max(1.0),
                );
                g3d.billboards
                    .prepare_overlay(ae_gizmos_render::BillboardPrepareParams {
                        queue: &self.render.render_state.queue,
                        device: &self.render.render_state.device,
                        world: &self.core.world,
                        view_proj: self.render.camera.build_view_projection_matrix(),
                        viewport_size: [vp_w, vp_h],
                        selected_entities: &self.editor.selected_entities[..],
                        hovered_entity: None,
                    });
            }
        }

        self.sync_ui_telemetry();

        let rs = &self.render.render_state;
        let rect_h = (rs.last_viewport_rect.max_y - rs.last_viewport_rect.min_y).round() as u32;
        let fallback_h = if rect_h > 0 { rect_h } else { rs.config.height };
        let vp_height_px = rs
            .viewport_texture
            .as_ref()
            .map_or(fallback_h, |vt| vt.height)
            .max(1);
        let is_play_paused = self.sim.is_editor_paused();
        let grid_scale = (self.editor.grid_enabled && self.window.mode == EngineMode::Edit)
            .then_some(self.editor.snapping.grid_size);
        let dt_2d = if is_play_paused {
            0.0
        } else {
            self.core.time.delta_time
        };
        let prepared_2d = ae_app::prepare_2d_overlays_with_grid(
            self.render.sprite_2d.as_mut(),
            rs,
            &self.core.world,
            &self.render.camera,
            &self.render.asset_manager,
            ae_app::Prepare2DOverlayOptions {
                render_enabled,
                is_2d,
                grid_scale,
                delta_time: dt_2d,
                viewport_height_px: vp_height_px,
            },
        );

        let mut overlays: Vec<&dyn ae_renderer::render::OverlayRenderer> = Vec::new();
        let mut editor_overlays: Vec<&dyn ae_renderer::render::OverlayRenderer> = Vec::new();
        if let Some((ref so, ref grid_opt)) = prepared_2d {
            overlays.push(so);
            if let Some(grid) = grid_opt {
                overlays.push(grid);
            }
        }
        if render_enabled && self.gizmos.debug.has_vertices() {
            overlays.push(&self.gizmos.debug);
        }
        if render_enabled && self.window.mode == EngineMode::Edit {
            if self.gizmos.line_overlay.has_vertices() {
                editor_overlays.push(&self.gizmos.line_overlay);
            }
            match &self.gizmos.mode {
                crate::gizmos_host::EditorGizmosMode::Mode3D(g3d) => {
                    editor_overlays.push(&g3d.billboards);
                    if has_gizmo_overlay {
                        editor_overlays.push(&g3d.renderer);
                    }
                }
                crate::gizmos_host::EditorGizmosMode::Mode2D(g2d) => {
                    if has_gizmo_overlay {
                        editor_overlays.push(&g2d.renderer);
                    }
                }
            }
        }

        if !self.ui.is_any_viewport_detached() {
            self.window.detached_viewport_scale = None;
        }
        let render_options = ae_renderer::render::RenderOptions {
            grid_enabled: self.editor.grid_enabled
                && self.window.mode == EngineMode::Edit
                && !is_2d,
            grid_scale: self.editor.snapping.grid_size,
            wireframe_enabled: self.editor.wireframe_enabled,
            scale_factor: self
                .window
                .detached_viewport_scale
                .unwrap_or_else(|| self.ui.scale_factor()),
            delta_time: self.core.time.delta_time,
            is_2d_mode: is_2d,
        };

        let selected_ent = self.editor.selected_entities.first().copied();
        self.scripting.refresh_inspector_snapshots(
            &mut self.sim,
            &self.core.world,
            selected_ent,
            is_play_paused,
        );
        let script_budget = self.sim.script_manager.budget_snapshot();

        let prev_vp_rect = self.render.render_state.last_viewport_rect;
        let mut ui_actions = Vec::new();
        let ui = &mut self.ui;
        let runtime_ui_pass = &mut self.runtime_ui_pass;
        let vp_format = self.render.render_state.config.format;
        let vp_logical_size = self
            .render
            .render_state
            .viewport_texture
            .as_ref()
            .map(|vt| [vt.logical_width, vt.logical_height]);
        let window_ref = &self.window.window;
        let mode = &self.window.mode;
        let editor = &self.editor;
        let camera = &self.render.camera;
        let graphics_settings = self.render.render_state.graphics_settings;
        let snapping = &self.editor.snapping;
        let asset_manager = &self.render.asset_manager;
        let event_bus = &self.core.event_bus;
        let scripting = ae_editor_ui::ui::EditorScriptingContext {
            status: ae_editor_ui::ui::EditorScriptingStatus {
                is_play_paused,
                is_script_compiling: self.scripting.is_compiling,
            },
            wasm_vm_preference: self.scripting.wasm_vm_preference,
            wasmtime_available: ae_app::is_wasmtime_compiled(),
            entity_scripts: &self.scripting.cached_entity_scripts,
            budget: script_budget,
            inspected_script_data: self.scripting.inspected_script_data.as_ref(),
        };
        let vfs_ref = self.sim.streaming.as_ref().map(|s| s.vfs().as_ref());
        let resolved_nine_slice = selected_ent
            .and_then(|ent| {
                self.core
                    .world
                    .get_copied::<ae_plugin_api::UiImage>(ent)
                    .ok()
            })
            .and_then(|img| img.sprite_id)
            .and_then(|sprite_id| {
                ae_app::resolve_sprite_texture_view_and_size(
                    sprite_id,
                    &self.render.asset_manager,
                    vfs_ref,
                )
            });
        if let Some((view, size)) = resolved_nine_slice {
            ui.ui_designer_state.nine_slice_texture_size = size;
            ui.ui_designer_state.nine_slice_texture_id = Some(
                ae_editor_ui::ui::iris_bridge::ui_designer::nine_slice_editor::NINE_SLICE_PREVIEW_TEXTURE_ID,
            );
            ui.set_external_texture(
                &self.render.render_state.device,
                ae_editor_ui::ui::iris_bridge::ui_designer::nine_slice_editor::NINE_SLICE_PREVIEW_TEXTURE_ID,
                Some(view),
            );
        } else {
            ui.ui_designer_state.nine_slice_texture_size = [64.0, 64.0];
            ui.ui_designer_state.nine_slice_texture_id = None;
            ui.set_external_texture(
                &self.render.render_state.device,
                ae_editor_ui::ui::iris_bridge::ui_designer::nine_slice_editor::NINE_SLICE_PREVIEW_TEXTURE_ID,
                None,
            );
        }
        if ui.is_panel_visible(ae_editor_ui::ui::panel_layout::PanelId::UiDesigner) {
            const UI_DESIGNER_IMAGE_TEXTURE_BASE: u64 = 9_200;
            const UI_DESIGNER_MAX_IMAGE_TEXTURES: usize = 64;
            let mut next_map = std::collections::BTreeMap::new();
            let mut next_slot = 0usize;
            for (_, img) in self
                .core
                .world
                .query::<(ae_ecs::Entity, &ae_plugin_api::UiImage)>()
                .iter()
            {
                let Some(sprite_id) = img.sprite_id else {
                    continue;
                };
                if next_map.contains_key(&sprite_id) || next_slot >= UI_DESIGNER_MAX_IMAGE_TEXTURES
                {
                    continue;
                }
                if let Some((view, _)) = ae_app::resolve_sprite_texture_view_and_size(
                    sprite_id,
                    &self.render.asset_manager,
                    vfs_ref,
                ) {
                    let tex_id = UI_DESIGNER_IMAGE_TEXTURE_BASE + next_slot as u64;
                    ui.set_external_texture(&self.render.render_state.device, tex_id, Some(view));
                    next_map.insert(sprite_id, tex_id);
                    next_slot += 1;
                }
            }
            for stale_slot in next_slot..ui.ui_designer_state.image_texture_ids.len() {
                ui.set_external_texture(
                    &self.render.render_state.device,
                    UI_DESIGNER_IMAGE_TEXTURE_BASE + stale_slot as u64,
                    None,
                );
            }
            if ui.ui_designer_state.image_texture_ids != next_map {
                ui.ui_designer_state.image_texture_ids = next_map;
                ui.tag_panel_redraw(ae_editor_ui::ui::panel_layout::PanelId::UiDesigner);
            }
        }
        let last_tex_count = self.render.asset_manager.texture_path_map.len();
        if last_tex_count > 0 && self.window.mode == EngineMode::Play {
            let vfs_ref = self.sim.streaming.as_ref().map(|s| s.vfs().as_ref());
            let _ = ae_app::sync_ui_textures_and_sprite_guids(
                &self.render.render_state.device,
                &self.render.asset_manager,
                vfs_ref,
                runtime_ui_pass,
            );
        }
        let a11y_settings = self
            .core
            .resources
            .get::<ae_ui::core::UiAccessibilitySettings>()
            .copied()
            .unwrap_or(ae_ui::core::UiAccessibilitySettings::DEFAULT);
        self.sim.ui_runtime.reduce_motion = a11y_settings.reduce_motion;
        self.sim.ui_runtime.pseudo_localization = a11y_settings.pseudo_localization;
        let _ = self
            .ui_a11y
            .sync_into_pass(a11y_settings, runtime_ui_pass, &mut self.os_tts);
        if let Some(update) = self.ui_a11y.take_tree_update() {
            self.screen_reader.update_if_active(update);
        }
        let a11y_actions = self.screen_reader.drain_actions();
        if self.window.mode == EngineMode::Play && !a11y_actions.is_empty() {
            let _ = ae_app::apply_a11y_action_requests(
                &mut self.core.world,
                &mut self.sim.ui_runtime,
                runtime_ui_pass,
                &a11y_actions,
            );
        }
        ae_app::simulation_host::ui::sync_layer_stack_bidirectional(
            &mut self.core.world,
            &mut self.sim.ui_runtime,
            runtime_ui_pass,
        );
        let world = &self.core.world;
        self.sim
            .ui_runtime
            .sync_text_animators_to_pass(runtime_ui_pass);
        let gizmos_2d = self.gizmos.as_2d();
        let loaded_scenes = self
            .sim
            .scene_manager
            .read_snapshot()
            .loaded_scenes
            .as_slice();
        let ui_style_engine = &self.sim.ui_runtime.style_engine;
        let ui_binding_diags = self.sim.ui_runtime.bindings.diagnostics();
        let ui_phase_timings = (
            self.sim.ui_runtime.assets_meta.last_style_cascade_us,
            self.sim.ui_runtime.assets_meta.last_binding_eval_us,
        );
        let dbg_enabled = ui.ui_designer_debugger_mut().is_some_and(|dbg| dbg.enabled);
        runtime_ui_pass.set_debugger_capture_enabled(dbg_enabled);
        let physics_2d = ae_editor_ui::ui::EditorPhysics2DContext {
            settings: self
                .core
                .resources
                .get::<ae_plugin_api::Physics2DSettings>(),
            debug_options: gizmos_2d.map(|g| &g.physics_2d_debug),
            debug_stats: gizmos_2d.map(|g| g.physics_2d_snapshot.stats),
        };
        #[cfg(feature = "mcp")]
        let mcp = &mut self.window.mcp;

        let mut ui_render_callback = |frame: ae_renderer::render::UiRenderFrameInfo<'_>| {
            let prev_scale = ui.scale_factor();
            ui.on_window_resized(frame.surface_size.0, frame.surface_size.1);
            if *mode == EngineMode::Play
                && let Some(vt) = frame.viewport_target
                && let Some(vp_px) = vp_logical_size
            {
                let scale = ui.scale_factor().max(1e-4);
                let ui_quality = self.sim.ui_runtime.quality_tier;
                let ui_hdr = ae_ui::ui_hdr_for_format(vp_format);
                let _ = runtime_ui_pass.try_load_system_fonts();
                if let Err(err) = runtime_ui_pass.render_world(
                    frame.device,
                    frame.queue,
                    frame.encoder,
                    world,
                    ae_ui::RuntimeUiRenderTarget {
                        color_view: &vt.view,
                        color_texture: Some(&vt.texture),
                        color_format: vp_format,
                        depth_view: frame.scene_depth_view,
                        target_size: vp_px,
                        logical_size: [vp_px[0] as f32 / scale, vp_px[1] as f32 / scale],
                        scale_factor: scale,
                        quality_tier: ui_quality,
                        hdr: ui_hdr,
                    },
                ) {
                    log::warn!("Play viewport UnifiedRuntimeUiPass error: {err:?}");
                } else if dbg_enabled {
                    runtime_ui_pass.sync_runtime_diagnostics(
                        world,
                        ui_style_engine,
                        ui_binding_diags,
                    );
                    runtime_ui_pass
                        .record_runtime_phase_timings(ui_phase_timings.0, ui_phase_timings.1);
                    if let Some(dbg) = ui.ui_designer_debugger_mut() {
                        runtime_ui_pass.sync_debugger_into(dbg);
                    }
                }
            } else if dbg_enabled
                && *mode == EngineMode::Edit
                && let Some(vp_px) = vp_logical_size
            {
                let scale = ui.scale_factor().max(1e-4);
                runtime_ui_pass.capture_edit_mode_diagnostics(
                    world,
                    [vp_px[0] as f32 / scale, vp_px[1] as f32 / scale],
                    scale,
                    ui_style_engine,
                    ui_binding_diags,
                );
                if let Some(dbg) = ui.ui_designer_debugger_mut() {
                    runtime_ui_pass.sync_debugger_into(dbg);
                }
            }
            let viewport_rect = ui.render(ae_editor_ui::ui::EditorUiRenderParams {
                device: frame.device,
                queue: frame.queue,
                encoder: frame.encoder,
                window: window_ref,
                window_surface_view: frame.surface_view,
                surface_size: frame.surface_size,
                viewport_texture_view: frame.viewport_target.map(|vt| &vt.view),
                fps,
                world,
                loaded_scenes,
                mode,
                undo_stack: &editor.undo_stack,
                redo_stack: &editor.redo_stack,
                graphics_settings: &graphics_settings,
                snapping,
                editor_state: editor,
                camera,
                models: &asset_manager.models,
                textures: &asset_manager.textures,
                shaders: &asset_manager.shaders,
                enabled_modules: &event_bus.enabled_modules,
                is_2d_mode: is_2d,
                scripting,
                physics_2d,
                ui_actions: &mut ui_actions,
            });
            if (ui.scale_factor() - prev_scale).abs() > f32::EPSILON {
                ui.on_window_resized(frame.surface_size.0, frame.surface_size.1);
                ui.invalidate_all();
            }
            #[cfg(feature = "mcp")]
            if let Some(session) = mcp.as_mut() {
                session.render_overlay(
                    frame.device,
                    frame.queue,
                    frame.encoder,
                    frame.surface_view,
                    frame.surface_size,
                    ui.scale_factor(),
                );
            }
            if (viewport_rect.max_x - viewport_rect.min_x) < 1.0 && ui.is_any_viewport_detached() {
                prev_vp_rect
            } else {
                viewport_rect
            }
        };

        let params = ae_renderer::render::RenderFrameParams {
            scene: &mut self.render.reusable_scene,
            camera,
            overlays: &overlays,
            editor_overlays: &editor_overlays,
            viewport_passes: &[],
            asset_manager,
            enabled_modules: &event_bus.enabled_modules,
            options: &render_options,
            ui_renderer: Some(&mut ui_render_callback),
        };

        let res = self.render.render_state.render(params);
        drop(overlays);
        if res.is_ok() {
            self.runtime_ui_pass.notify_submitted();
        }
        self.runtime_ui_pass
            .clear_world_dirty_flags(&mut self.core.world);
        let ui_events = self.runtime_ui_pass.drain_pending_events();
        let ui_hovers = self.runtime_ui_pass.drain_hover_transitions();
        let ptr_pos = self.play_viewport_logical_pos().unwrap_or([0.0, 0.0]);
        ae_app::simulation_host::ui::process_pass_ui_events(
            &mut self.core.world,
            &mut self.sim.ui_runtime,
            ui_events,
            ui_hovers,
            ptr_pos,
        );
        self.render.sync_camera_aspect_to_viewport();

        if let Err(e) = res {
            self.window.profiler.end_render();
            return Err(e);
        }

        if !ui_actions.is_empty() {
            self.process_ui_actions(ui_actions);
        }
        self.sync_viewport_cursor(false);
        self.sync_play_cursor_grab();
        self.window.profiler.end_render();
        Ok(())
    }

    fn populate_2d_physics_debug_and_handles(&mut self, is_edit_mode: bool) {
        let vp_rect = self.render.render_state.last_viewport_rect;
        let vp_h = ((vp_rect.max_y - vp_rect.min_y) * self.ui.scale_factor()).max(64.0);
        let (Some(g2d), debug_lines) = self.gizmos.split_2d_and_lines_mut() else {
            return;
        };
        g2d.physics_2d_debug.show_all_colliders = self.editor.show_all_colliders;
        g2d.physics_2d_debug.selected_entities.clear();
        for &ent in &self.editor.selected_entities {
            g2d.physics_2d_debug
                .selected_entities
                .insert(ent.to_bits().get());
        }
        self.sim
            .physics_2d
            .set_record_debug_rays(g2d.physics_2d_debug.show_query_rays);
        self.sim
            .physics_2d
            .extract_debug_snapshot(&g2d.physics_2d_debug, &mut g2d.physics_2d_snapshot);
        ae_gizmos_render::emit_physics_2d_debug_lines(
            &g2d.physics_2d_snapshot,
            &g2d.physics_2d_debug,
            0.0,
            debug_lines,
        );

        if is_edit_mode {
            if let Some(sel) = self.editor.primary_selected() {
                ae_editor::interactions::populate_entity_2d_handles(
                    &self.core.world,
                    sel,
                    &mut g2d.physics_2d_handles,
                );
                let half_size =
                    ae_editor::interactions::ortho_handle_half_size(&self.render.camera, vp_h);
                g2d.physics_2d_handles
                    .emit_overlay_lines(debug_lines, half_size, 0.02);
            } else {
                g2d.physics_2d_handles.clear_handles();
            }
        } else {
            g2d.physics_2d_handles.clear_handles();
        }
    }

    fn sync_gizmo_orientation(&mut self) {
        let gizmo_mode = self.editor.gizmo_mode;
        let gizmo_space = self.editor.gizmo_space;
        let primary_selected = self.editor.primary_selected();
        let entity_rot = primary_selected
            .and_then(|ent| {
                self.core
                    .world
                    .inspect::<ae_plugin_api::Rotation, _>(ent, |r| {
                        cgmath::Quaternion::new(r.w, r.x, r.y, r.z)
                    })
                    .ok()
            })
            .unwrap_or_else(|| cgmath::Quaternion::new(1.0, 0.0, 0.0, 0.0));
        match &mut self.gizmos.mode {
            crate::gizmos_host::EditorGizmosMode::Mode3D(g3d) => {
                g3d.transform.mode = gizmo_mode;
                g3d.transform.space = gizmo_space;
                g3d.transform.entity_rotation = entity_rot;
            }
            crate::gizmos_host::EditorGizmosMode::Mode2D(g2d) => {
                let angle_rad = if entity_rot.v.z.is_finite() && entity_rot.s.is_finite() {
                    2.0 * entity_rot.v.z.atan2(entity_rot.s)
                } else {
                    0.0
                };
                g2d.gizmo_2d.sync_config(gizmo_mode, gizmo_space, angle_rad);
            }
        }
    }

    fn prepare_edit_gizmo_overlay(&mut self, render_enabled: bool, is_2d: bool) -> bool {
        if !render_enabled || self.window.mode != EngineMode::Edit {
            if let Some(g2d) = self.gizmos.as_2d_mut() {
                g2d.renderer.clear();
            }
            return false;
        }
        if is_2d {
            let Some(ent) = self.editor.primary_selected() else {
                if let Some(g2d) = self.gizmos.as_2d_mut() {
                    g2d.renderer.clear();
                }
                return false;
            };
            let vp_rect = self.render.render_state.last_viewport_rect;
            let vp_h = ((vp_rect.max_y - vp_rect.min_y) * self.ui.scale_factor()).max(64.0);
            let Some(metrics) = ae_editor::interactions::metrics_for_primary_entity(
                &self.core.world,
                ent,
                &self.render.camera,
                vp_h,
            ) else {
                if let Some(g2d) = self.gizmos.as_2d_mut() {
                    g2d.renderer.clear();
                }
                return false;
            };
            let view_proj = self.render.camera.build_view_projection_matrix();
            let Some(g2d) = self.gizmos.as_2d_mut() else {
                return false;
            };
            g2d.renderer.prepare_overlay(
                &self.render.render_state.device,
                &self.render.render_state.queue,
                &g2d.gizmo_2d,
                &metrics,
                view_proj,
            );
            return g2d.renderer.has_vertices();
        }
        let Some(ent) = self.editor.primary_selected() else {
            return false;
        };
        let Some(pos) = ae_transform::world_translation_for_entity(&self.core.world, ent) else {
            return false;
        };

        let cam_pos = self.render.camera.position_vec3();
        let cam_f = self.render.camera.get_forward();
        let right_dir = self.render.camera.get_right();
        let up_dir = self.render.camera.get_up();
        let dist = (pos - cam_pos).dot(cam_f).abs().max(1e-6);
        let screen = self.gizmo_screen_params();
        let view_proj = self.render.camera.build_view_projection_matrix();

        let Some(g3d) = self.gizmos.as_3d_mut() else {
            return false;
        };
        g3d.renderer.prepare_overlay(
            &mut g3d.transform,
            ae_gizmos_render::GizmoOverlayPrepareParams {
                queue: &self.render.render_state.queue,
                gizmo_pos: pos,
                camera_distance: dist,
                view_proj,
                screen: &screen,
                cam_right: right_dir,
                cam_up: up_dir,
                cam_forward: cam_f,
                cam_pos,
            },
        );
        true
    }

    fn sync_ui_telemetry(&mut self) {
        let present_wait_ms = self.render.render_state.last_present_wait_secs * 1000.0;
        let ui_pass_ms = self
            .render
            .render_state
            .last_recording_timings
            .ui_pass_record_ms;
        let rec = self.render.render_state.last_recording_timings;
        self.window.profiler.ui_time = ui_pass_ms;
        self.window.profiler.render_prep.gpu_upload_ms =
            self.render.render_state.last_gpu_upload_ms;
        self.window.profiler.render_prep.cmd_record_ms = rec.shadow_pass_record_ms
            + rec.main_opaque_pass_record_ms
            + rec.post_process_pass_record_ms;

        if self.ui.is_stats_panel_open() {
            let now = std::time::Instant::now();
            let refresh_due = self.window.heavy_telemetry.last_sync.is_none_or(|prev| {
                now.duration_since(prev) >= std::time::Duration::from_millis(33)
            });
            if refresh_due {
                let (models_bytes, textures_bytes) = self.render.asset_manager.get_memory_usage();
                self.window.heavy_telemetry.last_sync = Some(now);
                self.window.heavy_telemetry.pacing_stats =
                    self.window.profiler.calculate_pacing_stats();
                self.window.heavy_telemetry.vram_stats = self
                    .render
                    .render_state
                    .get_vram_breakdown(&self.render.asset_manager);
                self.window.heavy_telemetry.memory_models_mb =
                    models_bytes as f32 / (1024.0 * 1024.0);
                self.window.heavy_telemetry.memory_textures_mb =
                    textures_bytes as f32 / (1024.0 * 1024.0);
            }
        }

        let heavy = self.window.heavy_telemetry;
        self.ui
            .update_telemetry(ae_editor_ui::ui::EditorTelemetrySnapshot {
                profiler_ecs_ms: self.window.profiler.ecs_time,
                profiler_physics_ms: self.window.profiler.physics_time,
                profiler_render_ms: (self.window.profiler.render_time
                    - present_wait_ms
                    - ui_pass_ms)
                    .max(0.0),
                profiler_present_ms: present_wait_ms,
                profiler_ui_ms: ui_pass_ms,
                profiler_frame_ms: self.window.profiler.total_frame_time,
                cpu_timings: self.window.profiler.get_cpu_sync_timings(present_wait_ms),
                pass_recording_timings: self.render.render_state.last_recording_timings,
                gpu_timings: self.render.render_state.last_gpu_timings,
                frame_pacing: self.window.profiler.frame_pacing,
                frame_pacing_stats: heavy.pacing_stats,
                draw_call_stats: self.render.render_state.last_render_stats.to_breakdown(),
                vram_stats: heavy.vram_stats,
                memory_models_mb: heavy.memory_models_mb,
                memory_textures_mb: heavy.memory_textures_mb,
                render_draw_calls: self.render.render_state.last_render_stats.draw_calls,
                render_triangles: self.render.render_state.last_render_stats.triangles,
                render_vertices: self.render.render_state.last_render_stats.vertices,
            });
        if !self.ui.has_gpu_adapter_info() {
            self.ui.set_gpu_adapter_info(
                &self.render.render_state.adapter_info.name,
                format!("{:?}", self.render.render_state.adapter_info.backend),
            );
        }
    }

    fn sync_play_cursor_grab(&mut self) {
        let should_grab = self.window.mode == EngineMode::Play
            && !self.sim.is_simulation_paused()
            && self.scripting.effective_cursor_lock(
                &self.sim,
                &self.core.world,
                self.render.is_2d(),
            );
        if should_grab && !self.window.is_cursor_grabbed {
            self.set_cursor_grab(true);
        } else if !should_grab && self.window.is_cursor_grabbed {
            self.set_cursor_grab(false);
        }
    }
}
