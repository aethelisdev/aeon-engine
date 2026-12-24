// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Directional navigation (`Explicit`/`Automatic`, `UiVirtualListNavHost`), `Tab`/`Shift+Tab`
//! cycling, virtual cursor stepping, `UiActionRouter` context/routing, `HoldToConfirmTracker`,
//! and multi-player device slot bindings (`0..=3`).

use super::pointer_controls::build_virtual_list_nav_host;
use super::runtime::UiRuntimeState;
use super::widget_dispatch::{
    activate_widget_entity, adjust_widget_step, dispatch_ui_trigger_event, step_tooltip_hover_all,
};
use ae_ecs::World;
use ae_input::{InputManager, KeyCode};
use ae_plugin_api::UiElement;
use ae_ui::flow::{
    HoldToConfirmConfig, HoldToConfirmPhase, LocalPlayerId, UiActionRoutingOutcome,
    UiActionTrigger, UiEventKind, UiInputContextEntry, UiInputContextTier, UiInputDeviceId,
    UiLayerKind, UiLogicalAction, UiNavDirection, UiShoulderDirection, step_directional_navigation,
    step_shoulder_tab_cycle,
};

const MAX_LOCAL_PLAYERS: usize = 4;

/// Polls directional arrows, `Tab`/`Shift+Tab`, virtual cursor analog stepping, and
/// [`UiActionRouter`](ae_ui::flow::UiActionRouter) for active Play UI navigation, synchronizing
/// updated player focus (`0..4`) back into `pass`.
pub fn step_navigation_and_action_router(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    pass: &mut ae_ui::UnifiedRuntimeUiPass,
    input: &InputManager,
    dt_sec: f32,
) {
    if runtime.layout.is_empty() {
        runtime.ensure_layout_solved(world);
    }
    if runtime.focus.focused_entity(LocalPlayerId(0)).is_some()
        || !runtime.layers.layers().is_empty()
    {
        runtime
            .interaction
            .action_router
            .push_context(UiInputContextEntry::standard_ui(
                "ae.menu",
                UiInputContextTier::Menu,
                None,
                false,
            ));
    } else {
        let _ = runtime
            .interaction
            .action_router
            .pop_context("ae.menu", None);
    }

    let dir_action = if input.is_key_just_pressed(KeyCode::ArrowUp) {
        Some((UiNavDirection::Up, UiLogicalAction::NavUp))
    } else if input.is_key_just_pressed(KeyCode::ArrowDown) {
        Some((UiNavDirection::Down, UiLogicalAction::NavDown))
    } else if input.is_key_just_pressed(KeyCode::ArrowLeft) {
        Some((UiNavDirection::Left, UiLogicalAction::NavLeft))
    } else if input.is_key_just_pressed(KeyCode::ArrowRight) {
        Some((UiNavDirection::Right, UiLogicalAction::NavRight))
    } else {
        None
    };
    if let Some((nav_dir, logical_act)) = dir_action
        && runtime.interaction.active_text_entity.is_none()
    {
        for player_idx in 0..MAX_LOCAL_PLAYERS {
            let player = LocalPlayerId(player_idx as u8);
            if player_idx > 0 && runtime.focus.focused_entity(player).is_none() {
                continue;
            }
            if !matches!(
                runtime
                    .interaction
                    .action_router
                    .route_action(player, &logical_act),
                UiActionRoutingOutcome::Handled { .. }
            ) {
                continue;
            }
            let mut vlist_ctx = build_virtual_list_nav_host(world, runtime, player);
            let _ = step_directional_navigation(
                player,
                nav_dir,
                world,
                &runtime.layout,
                &mut runtime.focus,
                &runtime.layers,
                vlist_ctx.as_mut().map(|(ctrl, host)| (ctrl, host)),
            );
            if let Some((ctrl, host)) = vlist_ctx {
                let list_ent = host.container_entity;
                let new_scroll = ctrl.scroll_offset;
                let changed = world
                    .mutate::<ae_plugin_api::UiVirtualList, _>(list_ent, |vl| {
                        if (vl.scroll_offset - new_scroll).abs() > 0.01 {
                            vl.scroll_offset = new_scroll;
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
                if changed {
                    let _ = ae_ui::widgets::sync_virtual_list_pool(
                        world,
                        list_ent,
                        |idx| format!("Item {idx}"),
                        Some(&mut runtime.dirty_tracker),
                    );
                }
            }
            pass.set_focused_entity_for_player(player, runtime.focus.focused_entity(player));
        }
    }

    let handled_switch_access =
        if pass.is_switch_access_enabled() && runtime.interaction.active_text_entity.is_none() {
            let switch_prev = input.is_action_just_pressed("UiSwitchPrev")
                || input.is_action_just_pressed("ui_switch_prev")
                || (input.is_key_just_pressed(KeyCode::Tab) && input.is_shift_pressed());
            let switch_next = input.is_action_just_pressed("UiSwitchNext")
                || input.is_action_just_pressed("ui_switch_next")
                || (input.is_key_just_pressed(KeyCode::Tab) && !input.is_shift_pressed());
            if switch_prev || switch_next {
                let stepped = if switch_prev {
                    pass.step_switch_access_prev()
                } else {
                    pass.step_switch_access_next()
                };
                if let Some(target) = stepped {
                    let _ = runtime.focus.set_focus(
                        LocalPlayerId(0),
                        Some(target),
                        world,
                        &runtime.layout,
                        &runtime.layers,
                    );
                }
                true
            } else {
                false
            }
        } else {
            false
        };

    if !handled_switch_access
        && input.is_key_just_pressed(KeyCode::Tab)
        && runtime.interaction.active_text_entity.is_none()
    {
        let (shoulder, logical_act) = if input.is_shift_pressed() {
            (UiShoulderDirection::Prev, UiLogicalAction::TabPrev)
        } else {
            (UiShoulderDirection::Next, UiLogicalAction::TabNext)
        };
        for player_idx in 0..MAX_LOCAL_PLAYERS {
            let player = LocalPlayerId(player_idx as u8);
            if player_idx > 0 && runtime.focus.focused_entity(player).is_none() {
                continue;
            }
            if !matches!(
                runtime
                    .interaction
                    .action_router
                    .route_action(player, &logical_act),
                UiActionRoutingOutcome::Handled { .. }
            ) {
                continue;
            }
            let _ = step_shoulder_tab_cycle(
                player,
                shoulder,
                world,
                &runtime.layout,
                &mut runtime.focus,
                &runtime.layers,
            );
            pass.set_focused_entity_for_player(player, runtime.focus.focused_entity(player));
        }
    }

    if !runtime.interaction.device_cursor_policy.cursor_visible() {
        let stick_x = {
            let x = input.get_axis("UiCursorX");
            if x.abs() > 0.01 {
                x
            } else {
                input.get_axis("ui_cursor_x")
            }
        };
        let stick_y = {
            let y = input.get_axis("UiCursorY");
            if y.abs() > 0.01 {
                y
            } else {
                input.get_axis("ui_cursor_y")
            }
        };
        let (ax, ay) = if stick_x.abs() > 0.01 || stick_y.abs() > 0.01 {
            (stick_x, stick_y)
        } else {
            (
                (f32::from(input.is_key_pressed(KeyCode::ArrowRight) as u8)
                    - f32::from(input.is_key_pressed(KeyCode::ArrowLeft) as u8))
                    * 0.5,
                (f32::from(input.is_key_pressed(KeyCode::ArrowDown) as u8)
                    - f32::from(input.is_key_pressed(KeyCode::ArrowUp) as u8))
                    * 0.5,
            )
        };
        if ax.abs() > 0.0 || ay.abs() > 0.0 {
            runtime.interaction.virtual_cursor.active = true;
            let pos = runtime.interaction.step_virtual_cursor(
                [ax, ay],
                dt_sec,
                runtime.default_viewport_rect,
                Some((world, &runtime.layout, &runtime.layers, LocalPlayerId(0))),
            );
            let _ = pass.dispatch_pointer_event(
                world,
                UiInputDeviceId::Gamepad(0),
                pos,
                UiEventKind::PointerMove,
            );
        }
    }

    sync_action_router_and_holds(world, runtime, pass, input, dt_sec);
    step_tooltip_hover_all(world, runtime, pass.hovered_entity(), dt_sec);
    sync_multiplayer_device_bindings(world, pass);
}

/// Synchronizes `UiActionRouter` contexts, steps `HoldToConfirmTracker`, routes Confirm/Adjust
/// actions against focused controls, and reports preloaded VRAM bytes into `pass`.
pub fn sync_action_router_and_holds(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    pass: &mut ae_ui::UnifiedRuntimeUiPass,
    input: &InputManager,
    dt_sec: f32,
) {
    if runtime.interaction.active_text_entity.is_some() {
        runtime
            .interaction
            .action_router
            .push_context(UiInputContextEntry::standard_ui(
                "ae.text_edit",
                UiInputContextTier::TextEdit,
                None,
                true,
            ));
    } else {
        let _ = runtime
            .interaction
            .action_router
            .pop_context("ae.text_edit", None);
    }
    if runtime
        .layers
        .layers()
        .iter()
        .any(|e| matches!(e.kind, UiLayerKind::Modal))
    {
        runtime
            .interaction
            .action_router
            .push_context(UiInputContextEntry::standard_ui(
                "ae.modal",
                UiInputContextTier::Modal,
                None,
                true,
            ));
    } else {
        let _ = runtime
            .interaction
            .action_router
            .pop_context("ae.modal", None);
    }

    for player_idx in 0..4u8 {
        let player = LocalPlayerId(player_idx);
        let focused = runtime.focus.focused_entity(player);
        let hold_held = (input.is_action_pressed("UiHoldConfirm")
            || input.is_action_pressed("ui_hold_confirm"))
            && player_idx == 0;
        if let HoldToConfirmPhase::Completed = runtime.interaction.hold_tracker.step(
            player,
            focused,
            hold_held,
            dt_sec,
            &HoldToConfirmConfig::default(),
        ) && let Some(target) = focused
        {
            dispatch_ui_trigger_event(
                world,
                runtime,
                Some(target),
                UiActionTrigger::HoldCompleted,
                Some("hold_completed".to_owned()),
            );
        }

        if (player_idx > 0 && focused.is_none())
            || (player_idx == 0 && runtime.interaction.active_text_entity.is_some())
        {
            continue;
        }
        let target_opt = if player_idx == 0 && runtime.interaction.virtual_cursor.active {
            pass.hovered_entity().or(focused)
        } else {
            focused
        };
        let Some(target) = target_opt else {
            continue;
        };
        if player_idx == 0 {
            let confirm = input.is_key_just_pressed(KeyCode::Enter)
                || input.is_action_just_pressed("UiConfirm")
                || input.is_action_just_pressed("ui_confirm");
            if confirm
                && matches!(
                    runtime
                        .interaction
                        .action_router
                        .route_action(player, &UiLogicalAction::Confirm),
                    UiActionRoutingOutcome::Handled { .. }
                )
            {
                activate_widget_entity(world, runtime, target, player_idx);
            }
            let step_delta = if input.is_key_just_pressed(KeyCode::ArrowRight)
                && matches!(
                    runtime
                        .interaction
                        .action_router
                        .route_action(player, &UiLogicalAction::NavRight),
                    UiActionRoutingOutcome::Handled { .. }
                ) {
                1
            } else if input.is_key_just_pressed(KeyCode::ArrowLeft)
                && matches!(
                    runtime
                        .interaction
                        .action_router
                        .route_action(player, &UiLogicalAction::NavLeft),
                    UiActionRoutingOutcome::Handled { .. }
                )
            {
                -1
            } else {
                0
            };
            if step_delta != 0 {
                let _ = adjust_widget_step(world, runtime, target, step_delta, player_idx);
            }
        }
    }

    let ime_preedit = runtime
        .interaction
        .active_text_entity
        .zip(runtime.interaction.text_edit.preedit.as_deref())
        .filter(|(_, s)| !s.is_empty())
        .map(|(ent, s)| (ent, s.to_owned()));
    pass.set_ime_preedit(ime_preedit);
    pass.set_preload_vram_bytes(runtime.assets_meta.total_preloaded_bytes());
    let _ = world.query::<&UiElement>().iter().next();
}

/// Ensures active secondary `UiCanvas` player slots (`1..=3`) are cleanly bound on `pass`.
pub fn sync_multiplayer_device_bindings(world: &World, pass: &mut ae_ui::UnifiedRuntimeUiPass) {
    let max_idx = world
        .query::<&ae_plugin_api::UiCanvas>()
        .iter()
        .filter_map(|c| c.player_index)
        .max()
        .unwrap_or(0)
        .min(3);
    for idx in 1..=max_idx {
        pass.player_router_mut()
            .bind_device(UiInputDeviceId::Gamepad(u32::from(idx)), LocalPlayerId(idx));
    }
}

/// Evaluates widget `:checked` (`UiCheckbox`/`UiRadioOption`) and `:disabled` (`!is_enabled` or
/// `!UiCanvasGroup.interactable`) cascade flags for `ent`.
pub(crate) fn resolve_entity_checked_and_disabled(
    world: &World,
    ent: ae_ecs::Entity,
) -> (bool, bool) {
    let checked = world
        .inspect::<ae_plugin_api::UiCheckbox, _>(ent, |c| c.is_checked)
        .unwrap_or_else(|_| {
            world
                .inspect::<ae_plugin_api::UiRadioOption, _>(ent, |r| r.is_selected)
                .unwrap_or(false)
        });
    let widget_enabled = check_any_enabled(world, ent);
    let group_interactable = ae_ui::is_canvas_group_chain_interactable(world, ent);
    (checked, !widget_enabled || !group_interactable)
}

fn check_any_enabled(world: &World, ent: ae_ecs::Entity) -> bool {
    macro_rules! check_enabled {
        ($($ty:ty),* $(,)?) => {
            $(if let Ok(en) = world.inspect::<$ty, _>(ent, |w| w.is_enabled) { return en; })*
        };
    }
    check_enabled!(
        ae_plugin_api::UiButton,
        ae_plugin_api::UiCheckbox,
        ae_plugin_api::UiSlider,
        ae_plugin_api::UiRadioOption,
        ae_plugin_api::UiSpinBox,
        ae_plugin_api::UiToggleGroup,
        ae_plugin_api::UiTextInput,
        ae_plugin_api::UiDropdown,
        ae_plugin_api::UiTabs,
        ae_plugin_api::UiTooltip,
        ae_plugin_api::UiContextMenu,
        ae_plugin_api::UiRadialMenu,
        ae_plugin_api::UiScrollBar,
        ae_plugin_api::UiScrollView,
        ae_plugin_api::UiSplitter,
        ae_plugin_api::UiColorPicker,
        ae_plugin_api::UiVirtualJoystick,
        ae_plugin_api::UiActionBar,
        ae_plugin_api::UiKeybindWidget,
        ae_plugin_api::UiVirtualList,
        ae_plugin_api::UiTreeView,
        ae_plugin_api::UiTable,
    );
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_input::ElementState;
    use ae_plugin_api::{Parent, UiAnchor, UiButton, UiCanvas, UiPanel};

    #[test]
    fn switch_access_tab_and_shift_tab_step_interactive_targets_without_double_stepping() {
        let Some((device, queue)) = crate::ui_a11y::tests::try_headless_gpu() else {
            return;
        };
        let target_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("switch_access_test_target"),
            size: wgpu::Extent3d {
                width: 128,
                height: 128,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let color_view = target_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let mut pass = ae_ui::UnifiedRuntimeUiPass::new(&device, &queue);
        let mut world = World::new();
        let mut runtime = UiRuntimeState::new();

        // Empty world / no interactive targets stays safely None.
        pass.set_switch_access_enabled(true);
        let mut input = InputManager::new();
        input.process_key_event(KeyCode::Tab, ElementState::Pressed);
        step_navigation_and_action_router(&mut world, &mut runtime, &mut pass, &input, 0.016);
        assert_eq!(pass.switch_access_active_entity(), None);
        assert_eq!(runtime.focus.focused_entity(LocalPlayerId(0)), None);

        let canvas = world.spawn((
            UiCanvas::default(),
            UiElement::stretched([0.0, 0.0], [1.0, 1.0], [0.0, 0.0], [0.0, 0.0]),
        ));
        let _passive_panel = world.spawn((
            Parent(canvas),
            UiElement::new(UiAnchor::TopLeft, [4.0, 4.0], [100.0, 20.0]),
            UiPanel::default(),
        ));
        let btn_a = world.spawn((
            Parent(canvas),
            UiElement::new(UiAnchor::TopLeft, [8.0, 32.0], [60.0, 24.0]),
            UiButton::new("First"),
        ));
        let btn_b = world.spawn((
            Parent(canvas),
            UiElement::new(UiAnchor::TopLeft, [8.0, 64.0], [60.0, 24.0]),
            UiButton::new("Second"),
        ));
        runtime.ensure_layout_solved(&world);

        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let _ = pass.render_world(
            &device,
            &queue,
            &mut enc,
            &world,
            ae_ui::RuntimeUiRenderTarget {
                color_view: &color_view,
                color_texture: Some(&target_tex),
                color_format: wgpu::TextureFormat::Rgba8Unorm,
                depth_view: None,
                target_size: [128, 128],
                logical_size: [128.0, 128.0],
                scale_factor: 1.0,
                quality_tier: ae_ui::core::UiQualityTier::High,
                hdr: ae_ui::core::UiHdrConfig::SDR_IDENTITY,
            },
        );
        assert_eq!(pass.switch_scanner_mut().target_count(), 2);

        // Initial target is btn_a; Tab advances once to btn_b (not double-stepped).
        let mut tab_input = InputManager::new();
        tab_input.process_key_event(KeyCode::Tab, ElementState::Pressed);
        step_navigation_and_action_router(&mut world, &mut runtime, &mut pass, &tab_input, 0.016);
        assert_eq!(pass.switch_access_active_entity(), Some(btn_b));
        assert_eq!(runtime.focus.focused_entity(LocalPlayerId(0)), Some(btn_b));

        // Shift+Tab moves back to btn_a.
        let mut shift_tab = InputManager::new();
        shift_tab.process_key_event(KeyCode::ShiftLeft, ElementState::Pressed);
        shift_tab.process_key_event(KeyCode::Tab, ElementState::Pressed);
        step_navigation_and_action_router(&mut world, &mut runtime, &mut pass, &shift_tab, 0.016);
        assert_eq!(pass.switch_access_active_entity(), Some(btn_a));
        assert_eq!(runtime.focus.focused_entity(LocalPlayerId(0)), Some(btn_a));
    }
}
