// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Keyboard, gamepad, and pointer activation logic for atomic interactive controls (`UiButton`,
//! `UiCheckbox`, `UiRadioOption`/`UiToggleGroup`, `UiSlider`, `UiSpinBox`).
//!
//! Mutates widget ECS state cleanly, invalidates affected paint layers via `UiDirtyTracker`,
//! emits audio/haptic cues, and queues `.aeuiaction` `Click` / `ValueChanged` events.

use crate::atomic_groups::resolve_option_group_entity;
use crate::registry_builtin::BuiltinWidget;
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    EntityGuid, Parent, UiButton, UiCanvasGroup, UiCheckbox, UiDirtyFlags, UiElement,
    UiRadioOption, UiSlider, UiSpinBox, UiToggleGroup,
};
use ae_ui_core::contract::trait_def::UiWidgetAdapter;
use ae_ui_core::dirty::{DirtyReason, UiDirtyTracker};
use ae_ui_core::traits::{UiFeedbackEvent, UiFeedbackQueue};
use ae_ui_flow::action_graph::{UiActionEvent, UiActionTrigger};

const PAINT_DIRTY: UiDirtyFlags = UiDirtyFlags {
    paint_dirty: true,
    ..UiDirtyFlags::clean()
};
const MAX_ANCESTOR_HOPS: usize = 64;

/// Keyboard/gamepad/pointer command dispatched onto a focused or clicked atomic widget entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AtomicWidgetCommand {
    /// Primary activation (`Enter`, `Space`, gamepad `Submit`, or pointer click release).
    Activate,
    /// Discrete increment/decrement (`ArrowLeft`/`Right`/`Up`/`Down` or gamepad D-pad steps).
    AdjustStep {
        /// Signed discrete step count (negative decreases value, positive increases value).
        delta_steps: i32,
    },
}

/// Summary returned by [`dispatch_atomic_widget_command`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AtomicWidgetInteractionOutcome {
    /// `true` when an interactive component accepted and processed the command.
    pub handled: bool,
    /// `true` when widget value or selection changed (false when clamped at bounds or disabled).
    pub value_changed: bool,
    /// Sibling radio/toggle option entities automatically deselected during mutual exclusion.
    pub deselected_siblings: Vec<Entity>,
}

/// Shared execution context passed to [`dispatch_atomic_widget_command`].
pub struct AtomicWidgetInteractionContext<'a> {
    /// Mutable UI ECS world holding widgets, elements, and parent hierarchy.
    pub world: &'a mut World,
    /// Optional dirty tracker notified with `PaintDirty` when visual values mutate.
    pub dirty_tracker: Option<&'a mut UiDirtyTracker>,
    /// Queue receiving emitted [`UiActionEvent`] triggers for `.aeuiaction` evaluation.
    pub action_events: &'a mut Vec<UiActionEvent>,
    /// Audio/haptic queue receiving standard interaction cues (`ui.click`, `ui.toggle`, `ui.step`).
    pub feedback_queue: &'a mut UiFeedbackQueue,
    /// Local player slot initiating this interaction.
    pub player_index: u8,
}

/// Dispatches keyboard/gamepad/click interaction `cmd` onto `entity` and emits resulting
/// `Click` / `ValueChanged` action-graph events plus feedback cues.
pub fn dispatch_atomic_widget_command(
    entity: Entity,
    cmd: AtomicWidgetCommand,
    ctx: &mut AtomicWidgetInteractionContext<'_>,
) -> AtomicWidgetInteractionOutcome {
    if !is_entity_visible_and_interactable(ctx.world, entity) {
        return AtomicWidgetInteractionOutcome::default();
    }

    match cmd {
        AtomicWidgetCommand::Activate => activate_entity(entity, ctx),
        AtomicWidgetCommand::AdjustStep { delta_steps } => {
            if delta_steps == 0 {
                AtomicWidgetInteractionOutcome::default()
            } else {
                adjust_numeric_step(entity, delta_steps, ctx)
            }
        }
    }
}

fn activate_entity(
    entity: Entity,
    ctx: &mut AtomicWidgetInteractionContext<'_>,
) -> AtomicWidgetInteractionOutcome {
    if let Ok(enabled) = ctx.world.inspect::<UiButton, _>(entity, |b| b.is_enabled) {
        if !enabled {
            return AtomicWidgetInteractionOutcome::default();
        }
        emit_action(entity, UiActionTrigger::Click, ctx);
        emit_sound("ui.click", 0.85, ctx.feedback_queue);
        return AtomicWidgetInteractionOutcome {
            handled: true,
            value_changed: false,
            deselected_siblings: Vec::new(),
        };
    }

    if let Ok(checkbox) = ctx.world.get_mut::<UiCheckbox>(entity) {
        if !checkbox.is_enabled {
            return AtomicWidgetInteractionOutcome::default();
        }
        checkbox.is_checked = !checkbox.is_checked;
        mark_paint_dirty(entity, ctx);
        emit_action(entity, UiActionTrigger::Click, ctx);
        emit_action(
            entity,
            UiActionTrigger::ValueChanged {
                widget_type: BuiltinWidget::<UiCheckbox>::static_type_name().to_string(),
                property: "is_checked".to_string(),
            },
            ctx,
        );
        emit_sound("ui.toggle", 0.80, ctx.feedback_queue);
        return AtomicWidgetInteractionOutcome {
            handled: true,
            value_changed: true,
            deselected_siblings: Vec::new(),
        };
    }

    if ctx.world.has::<UiRadioOption>(entity) {
        return activate_radio_option(entity, ctx);
    }

    AtomicWidgetInteractionOutcome::default()
}

fn activate_radio_option(
    entity: Entity,
    ctx: &mut AtomicWidgetInteractionContext<'_>,
) -> AtomicWidgetInteractionOutcome {
    let Ok((explicit_group, was_selected, opt_enabled)) = ctx
        .world
        .inspect::<UiRadioOption, _>(entity, |o| (o.group_guid, o.is_selected, o.is_enabled))
    else {
        return AtomicWidgetInteractionOutcome::default();
    };
    if !opt_enabled {
        return AtomicWidgetInteractionOutcome::default();
    }

    let group_ent = resolve_option_group_entity(ctx.world, entity, explicit_group);
    let (allow_switch_off, multi_select, group_enabled) = match group_ent {
        Some(ge) => ctx
            .world
            .inspect::<UiToggleGroup, _>(ge, |g| (g.allow_switch_off, g.multi_select, g.is_enabled))
            .unwrap_or((false, false, true)),
        None => (false, false, true),
    };
    if !group_enabled {
        return AtomicWidgetInteractionOutcome::default();
    }

    let next_selected = if multi_select {
        !was_selected
    } else {
        !(was_selected && allow_switch_off)
    };

    if next_selected == was_selected {
        return AtomicWidgetInteractionOutcome {
            handled: true,
            value_changed: false,
            deselected_siblings: Vec::new(),
        };
    }

    if let Ok(opt) = ctx.world.get_mut::<UiRadioOption>(entity) {
        opt.is_selected = next_selected;
    }
    mark_paint_dirty(entity, ctx);

    let mut deselected = Vec::new();
    if next_selected && !multi_select {
        let same_group_siblings: Vec<Entity> = ctx
            .world
            .query::<(Entity, &UiRadioOption)>()
            .iter()
            .filter_map(|(other_ent, other_opt)| {
                if other_ent == entity || !other_opt.is_selected {
                    return None;
                }
                let other_group =
                    resolve_option_group_entity(ctx.world, other_ent, other_opt.group_guid);
                (other_group == group_ent).then_some(other_ent)
            })
            .collect();

        for sibling in same_group_siblings {
            if let Ok(other_opt) = ctx.world.get_mut::<UiRadioOption>(sibling) {
                other_opt.is_selected = false;
            }
            mark_paint_dirty(sibling, ctx);
            emit_action(
                sibling,
                UiActionTrigger::ValueChanged {
                    widget_type: BuiltinWidget::<UiRadioOption>::static_type_name().to_string(),
                    property: "is_selected".to_string(),
                },
                ctx,
            );
            deselected.push(sibling);
        }
    }

    if let Some(ge) = group_ent {
        let target_guid = ctx.world.get_copied::<EntityGuid>(entity).ok();
        if let Ok(group) = ctx.world.get_mut::<UiToggleGroup>(ge) {
            group.active_option = if next_selected { target_guid } else { None };
        }
    }

    emit_action(entity, UiActionTrigger::Click, ctx);
    emit_action(
        entity,
        UiActionTrigger::ValueChanged {
            widget_type: BuiltinWidget::<UiRadioOption>::static_type_name().to_string(),
            property: "is_selected".to_string(),
        },
        ctx,
    );
    emit_sound("ui.toggle", 0.80, ctx.feedback_queue);

    AtomicWidgetInteractionOutcome {
        handled: true,
        value_changed: true,
        deselected_siblings: deselected,
    }
}

fn adjust_numeric_step(
    entity: Entity,
    delta_steps: i32,
    ctx: &mut AtomicWidgetInteractionContext<'_>,
) -> AtomicWidgetInteractionOutcome {
    if let Ok(slider) = ctx.world.get_mut::<UiSlider>(entity) {
        if !slider.is_enabled {
            return AtomicWidgetInteractionOutcome::default();
        }
        let lo = slider.min.min(slider.max);
        let hi = slider.min.max(slider.max);
        let base_step = slider
            .step
            .filter(|s| s.is_finite() && *s > 0.0)
            .unwrap_or_else(|| ((hi - lo) * 0.05).max(0.01));
        let candidate = slider.value + (delta_steps as f32) * base_step;
        let next = if candidate.is_finite() {
            candidate.clamp(lo, hi)
        } else {
            slider.value
        };
        if (slider.value - next).abs() <= f32::EPSILON {
            return AtomicWidgetInteractionOutcome {
                handled: true,
                value_changed: false,
                deselected_siblings: Vec::new(),
            };
        }
        slider.value = next;
        mark_paint_dirty(entity, ctx);
        emit_action(
            entity,
            UiActionTrigger::ValueChanged {
                widget_type: BuiltinWidget::<UiSlider>::static_type_name().to_string(),
                property: "value".to_string(),
            },
            ctx,
        );
        emit_sound("ui.step", 0.60, ctx.feedback_queue);
        return AtomicWidgetInteractionOutcome {
            handled: true,
            value_changed: true,
            deselected_siblings: Vec::new(),
        };
    }

    if let Ok(spin) = ctx.world.get_mut::<UiSpinBox>(entity) {
        if !spin.is_enabled {
            return AtomicWidgetInteractionOutcome::default();
        }
        let changed = spin.step_by(delta_steps);
        if changed {
            mark_paint_dirty(entity, ctx);
            emit_action(
                entity,
                UiActionTrigger::ValueChanged {
                    widget_type: BuiltinWidget::<UiSpinBox>::static_type_name().to_string(),
                    property: "value".to_string(),
                },
                ctx,
            );
            emit_sound("ui.step", 0.60, ctx.feedback_queue);
        }
        return AtomicWidgetInteractionOutcome {
            handled: true,
            value_changed: changed,
            deselected_siblings: Vec::new(),
        };
    }

    AtomicWidgetInteractionOutcome::default()
}

fn is_entity_visible_and_interactable(world: &World, entity: Entity) -> bool {
    let Ok(elem) = world.get_copied::<UiElement>(entity) else {
        return false;
    };
    if !elem.visible {
        return false;
    }

    let mut cursor = Some(entity);
    let mut hops = 0usize;
    while let Some(curr) = cursor {
        if let Ok(group) = world.get_copied::<UiCanvasGroup>(curr) {
            if !group.interactable {
                return false;
            }
            if group.ignore_parent_groups {
                break;
            }
        }
        hops += 1;
        if hops >= MAX_ANCESTOR_HOPS {
            break;
        }
        cursor = world.get_copied::<Parent>(curr).ok().map(|p| p.0);
    }
    true
}

fn mark_paint_dirty(entity: Entity, ctx: &mut AtomicWidgetInteractionContext<'_>) {
    if let Some(tracker) = ctx.dirty_tracker.as_deref_mut() {
        let _ = tracker.mark_dirty(ctx.world, entity, PAINT_DIRTY, DirtyReason::StyleChanged);
    }
}

fn emit_action(
    entity: Entity,
    trigger: UiActionTrigger,
    ctx: &mut AtomicWidgetInteractionContext<'_>,
) {
    let guid = ctx.world.get_copied::<EntityGuid>(entity).ok();
    ctx.action_events.push(UiActionEvent {
        source_guid: guid,
        trigger,
        player_index: ctx.player_index,
    });
}

fn emit_sound(cue: &str, volume: f32, queue: &mut UiFeedbackQueue) {
    queue.push(UiFeedbackEvent::PlaySound {
        asset_guid: None,
        cue: cue.to_string(),
        volume,
    });
}
