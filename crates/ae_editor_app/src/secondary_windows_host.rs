// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Host bridge connecting [`irisui::workbench::SecondaryWindowManager`] to [`EditorSession`]
//! so `Export Project` and every detached dock panel run in custom frameless OS windows.

use crate::actions::process_ui_actions;
use crate::session::EditorSession;
use ae_editor_ui::ui::SecondaryWindowHostData;
use irisui::winit::SecondaryWindowId;
use irisui::workbench::{SecondaryWindowAction, SecondaryWindowGpuHandles, SecondaryWindowManager};
use winit::event_loop::ActiveEventLoop;

/// Drains queued secondary window open/close/focus commands from `session.ui` and applies them
/// against `event_loop` using the editor's single shared `wgpu::Device` / `wgpu::Queue`.
/// Returns the number of commands processed so the caller can repaint the main window on changes.
pub fn process_secondary_window_commands(
    event_loop: &ActiveEventLoop,
    session: &mut EditorSession,
    manager: &mut SecondaryWindowManager,
) -> usize {
    let commands = session.ui.take_secondary_window_commands();
    if commands.is_empty() {
        return 0;
    }
    let count = commands.len();
    let gpu = SecondaryWindowGpuHandles {
        instance: &session.render.render_state.instance,
        device: &session.render.render_state.device,
        queue: &session.render.render_state.queue,
        base_config: &session.render.render_state.config,
    };
    let theme = session.ui.active_theme();
    for cmd in commands {
        let opening_id = match &cmd {
            irisui::winit::SecondaryWindowCommand::Open(spec) if !manager.contains(spec.id) => {
                Some(spec.id)
            }
            _ => None,
        };
        match manager.apply_command(event_loop, &gpu, &theme, cmd) {
            Ok(_) => {
                if let Some(win_id) = opening_id
                    && let Some(ui_host) = manager.ui_host_mut(win_id)
                {
                    ae_editor_ui::ui::icons::register_editor_svg_icons(
                        ui_host,
                        gpu.device,
                        gpu.queue,
                        session.window.window.scale_factor() as f32,
                    );
                }
            }
            Err(err) => log::warn!("Secondary OS window command failed: {err}"),
        }
    }
    count
}

/// Renders one detached secondary OS window frame and dispatches any emitted domain actions.
/// Returns `true` when emitted actions or closing may require repainting the main window.
pub fn render_secondary_window(
    session: &mut EditorSession,
    manager: &mut SecondaryWindowManager,
    id: SecondaryWindowId,
) -> bool {
    let mut emitted_actions = Vec::new();
    let device = &session.render.render_state.device;
    let queue = &session.render.render_state.queue;
    if session.ui.is_viewport_secondary_window(id)
        && let Some(ui_host) = manager.ui_host_mut(id)
    {
        let vp_view = session
            .render
            .render_state
            .viewport_texture
            .as_ref()
            .map(|vt| &vt.view);
        ui_host.set_external_texture(
            device,
            ae_editor_ui::ui::iris_bridge::VIEWPORT_TEXTURE_ID,
            vp_view,
        );
    }
    if id == ae_editor_ui::ui::iris_bridge::export_modal::EXPORT_WINDOW_ID
        && let Some(ui_host) = manager.ui_host_mut(id)
    {
        let icon_view = crate::actions::export::sync_export_icon_preview(
            device,
            queue,
            &mut session.host_io.export_icon_preview,
            session.ui.export_modal_mut(),
        );
        ui_host.set_external_texture(
            device,
            ae_editor_ui::ui::iris_bridge::export_modal::EXPORT_ICON_PREVIEW_TEXTURE_ID,
            icon_view,
        );
    }
    let script_budget = session.sim.script_manager.budget_snapshot();
    let scripting = ae_editor_ui::ui::EditorScriptingContext {
        status: ae_editor_ui::ui::EditorScriptingStatus {
            is_play_paused: session.sim.is_editor_paused(),
            is_script_compiling: session.scripting.is_compiling,
        },
        wasm_vm_preference: session.scripting.wasm_vm_preference,
        wasmtime_available: ae_app::is_wasmtime_compiled(),
        entity_scripts: &session.scripting.cached_entity_scripts,
        budget: script_budget,
        inspected_script_data: session.scripting.inspected_script_data.as_ref(),
    };
    let gizmos_2d = session.gizmos.as_2d();
    let physics_2d = ae_editor_ui::ui::EditorPhysics2DContext {
        settings: session
            .core
            .resources
            .get::<ae_plugin_api::Physics2DSettings>(),
        debug_options: gizmos_2d.map(|g| &g.physics_2d_debug),
        debug_stats: gizmos_2d.map(|g| g.physics_2d_snapshot.stats),
    };
    let host_data = SecondaryWindowHostData {
        mode: &session.window.mode,
        is_2d_mode: session.render.dimension_mode.is_2d(),
        camera: &session.render.camera,
        world: &session.core.world,
        editor_state: &session.editor,
        graphics_settings: &session.render.render_state.graphics_settings,
        snapping: &session.editor.snapping,
        enabled_modules: &session.core.event_bus.enabled_modules,
        textures: &session.render.asset_manager.textures,
        models: &session.render.asset_manager.models,
        scripting,
        physics_2d,
        has_viewport_texture: session.render.render_state.viewport_texture.is_some(),
        can_undo: !session.editor.undo_stack.is_empty(),
        can_redo: !session.editor.redo_stack.is_empty(),
    };
    let mut vp_body_rect: Option<(ae_camera::ViewportRect, f32)> = None;
    let ui = &mut session.ui;
    let render_res = manager.render_window(id, device, queue, |scope, frame_ctx| {
        if ui.is_viewport_secondary_window(id) {
            let tb = ae_editor_ui::ui::secondary_windows::SECONDARY_TITLEBAR_HEIGHT;
            let b = ae_editor_ui::ui::secondary_windows::SECONDARY_SHELL_BORDER;
            vp_body_rect = Some((
                ae_camera::ViewportRect {
                    min_x: b,
                    min_y: tb + b,
                    max_x: (frame_ctx.logical_size.width - b).max(b + 1.0),
                    max_y: (frame_ctx.logical_size.height - b).max(tb + b + 1.0),
                },
                frame_ctx.zoom_factor.max(0.25),
            ));
        }
        emitted_actions = ui.render_secondary_window(id, scope, frame_ctx, host_data);
    });
    if let Some((vp_rect, vp_scale)) = vp_body_rect {
        session.render.render_state.last_viewport_rect = vp_rect;
        session.window.detached_viewport_scale = Some(vp_scale);
    }
    let mut main_dirty = false;
    match render_res {
        Ok(SecondaryWindowAction::Close) => {
            if id == ae_editor_ui::ui::iris_bridge::export_modal::EXPORT_WINDOW_ID {
                session.host_io.export_icon_preview.clear();
                session.ui.export_modal_mut().has_icon_preview = false;
            }
            manager.close(id);
            session.ui.handle_secondary_window_closed(id);
            main_dirty = true;
        }
        Ok(_) => {}
        Err(err) => log::warn!("Secondary OS window render error ({id:?}): {err}"),
    }
    if !emitted_actions.is_empty() {
        let _ = process_ui_actions(session, emitted_actions);
        main_dirty = true;
    }
    main_dirty
}
