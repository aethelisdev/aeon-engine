// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Per-frame scratch population helpers supplying live `interaction_states`, `image_extents`,
//! `icon_textures`, and `ime_preedit` into [`UiDrawStreamContext`](ae_ui_reactive::UiDrawStreamContext)
//! without rebuilding intermediate allocations inside `UnifiedRuntimeUiPass::render_world_with_dt`.

use crate::live_debugger::UiDebuggerState;
use crate::runtime_ui_debug::emit_stream_with_profile;
use crate::runtime_ui_input::RuntimeUiInputState;
use crate::unified_renderer::UnifiedUiRenderer;
use ae_ecs::{Entity, World};
use ae_plugin_api::{Parent, UiCanvasGroup, UiElement};
use ae_ui_core::{SolvedCanvasLayout, UiDirtyTracker, UiParticlePool, UiTextMeasurer};
use ae_ui_flow::LocalPlayerId;
use ae_ui_reactive::{ResolvedUiDrawStream, UiDrawStreamContext, UiInteractionState};
use std::collections::BTreeMap;

/// Shared inputs for emitting one canvas [`ResolvedUiDrawStream`] with optional debug profiling.
pub(crate) struct CanvasStreamEmitEnv<'a> {
    pub world: &'a World,
    pub layout: &'a SolvedCanvasLayout,
    pub particle_pools: &'a BTreeMap<Entity, UiParticlePool>,
    pub text_animators: &'a BTreeMap<Entity, ae_ui_reactive::UiTextAnimator>,
    pub text_anim_elapsed_sec: f32,
    pub text_measurer: &'a dyn UiTextMeasurer,
    pub interaction_states: &'a BTreeMap<Entity, UiInteractionState>,
    pub image_extents: &'a BTreeMap<u64, [f32; 2]>,
    pub icon_textures: &'a BTreeMap<String, u64>,
    pub ime_preedit: Option<(Entity, &'a str)>,
    pub max_particles_budget: u32,
    pub reduce_motion: bool,
    pub pseudo_localization: bool,
    pub debugger_capture_enabled: bool,
    pub dirty_tracker: &'a UiDirtyTracker,
}

pub(crate) fn step_and_emit_canvas_stream(
    env: CanvasStreamEmitEnv<'_>,
    debugger: &mut UiDebuggerState,
) -> ResolvedUiDrawStream {
    let pool_refs: BTreeMap<Entity, &UiParticlePool> = env
        .particle_pools
        .iter()
        .map(|(&ent, pool)| (ent, pool))
        .collect();
    let anim_refs: BTreeMap<Entity, (&ae_ui_reactive::UiTextAnimator, f32)> = env
        .text_animators
        .iter()
        .map(|(&ent, anim)| (ent, (anim, env.text_anim_elapsed_sec)))
        .collect();
    let mut stream_ctx = UiDrawStreamContext::new(env.text_measurer);
    stream_ctx.max_particles_budget = env.max_particles_budget;
    stream_ctx.reduce_motion = env.reduce_motion;
    stream_ctx.pseudo_localization = env.pseudo_localization;
    stream_ctx.ime_preedit = env.ime_preedit;
    if !env.interaction_states.is_empty() {
        stream_ctx.interaction_states = Some(env.interaction_states);
    }
    if !env.image_extents.is_empty() {
        stream_ctx.image_extents = Some(env.image_extents);
    }
    if !env.icon_textures.is_empty() {
        stream_ctx.icon_textures = Some(env.icon_textures);
    }
    if !anim_refs.is_empty() {
        stream_ctx.text_animators = Some(&anim_refs);
    }
    if !pool_refs.is_empty() {
        stream_ctx.particle_pools = Some(&pool_refs);
    }
    if env.debugger_capture_enabled {
        emit_stream_with_profile(
            env.world,
            env.layout,
            &stream_ctx,
            env.dirty_tracker,
            debugger,
        )
    } else {
        ae_ui_reactive::build_resolved_draw_stream(env.world, env.layout, &stream_ctx)
    }
}

/// Reusable per-frame buffers forwarded to `build_resolved_draw_stream`.
pub(crate) struct RuntimeDrawStreamScratch {
    pub(crate) interaction_states: BTreeMap<Entity, UiInteractionState>,
    pub(crate) image_extents: BTreeMap<u64, [f32; 2]>,
    pub(crate) icon_textures: BTreeMap<String, u64>,
    pub(crate) ime_preedit: Option<(Entity, String)>,
}

impl RuntimeDrawStreamScratch {
    pub(crate) const fn new() -> Self {
        Self {
            interaction_states: BTreeMap::new(),
            image_extents: BTreeMap::new(),
            icon_textures: BTreeMap::new(),
            ime_preedit: None,
        }
    }

    /// Refreshes all three live maps from `world`, `input_state`, `focused_entities`, and
    /// `renderer`'s active texture registry.
    pub(crate) fn refresh(
        &mut self,
        world: &World,
        renderer: &UnifiedUiRenderer,
        input_state: &RuntimeUiInputState,
        focused_entities: &BTreeMap<LocalPlayerId, Option<Entity>>,
    ) {
        populate_interaction_states(
            &mut self.interaction_states,
            world,
            input_state.hovered_entity(),
            input_state.pressed_entity(),
            focused_entities,
        );
        renderer
            .textures()
            .collect_image_extents(&mut self.image_extents);
        renderer
            .textures()
            .collect_icon_textures(&mut self.icon_textures);
    }
}

fn populate_interaction_states(
    states: &mut BTreeMap<Entity, UiInteractionState>,
    world: &World,
    hovered: Option<Entity>,
    pressed: Option<Entity>,
    focused_entities: &BTreeMap<LocalPlayerId, Option<Entity>>,
) {
    states.clear();
    if let Some(ent) = hovered {
        states.entry(ent).or_default().hovered = true;
    }
    if let Some(ent) = pressed {
        states.entry(ent).or_default().pressed = true;
    }
    for focused in focused_entities.values().flatten() {
        states.entry(*focused).or_default().focused = true;
    }
    let mut any_disabled_group = false;
    for (ent, group) in world.query::<(Entity, &UiCanvasGroup)>().iter() {
        if !group.interactable {
            any_disabled_group = true;
            states.entry(ent).or_default().disabled = true;
        }
    }
    // Fast-path: only scan passive UI elements when at least one UiCanvasGroup disables input.
    if any_disabled_group {
        for (ent, _) in world.query::<(Entity, &UiElement)>().iter() {
            if !is_canvas_group_chain_interactable(world, ent) {
                states.entry(ent).or_default().disabled = true;
            }
        }
    }
}

/// Returns `true` when `ent` and all ancestor [`UiCanvasGroup`] nodes permit interaction
/// (respecting [`UiCanvasGroup::ignore_parent_groups`]).
#[must_use]
pub fn is_canvas_group_chain_interactable(world: &World, ent: Entity) -> bool {
    let mut current = Some(ent);
    let mut depth = 0usize;
    while let Some(node) = current
        && depth < 64
    {
        if let Ok(group) = world.get_copied::<UiCanvasGroup>(node) {
            if !group.interactable {
                return false;
            }
            if group.ignore_parent_groups {
                break;
            }
        }
        current = world.get_copied::<Parent>(node).ok().map(|p| p.0);
        depth += 1;
    }
    true
}

impl crate::runtime_ui_pass::UnifiedRuntimeUiPass {
    /// Returns whether Switch-Access target scanning is enabled over rendered UI entities.
    #[must_use]
    pub const fn is_switch_access_enabled(&self) -> bool {
        self.switch_access_enabled
    }

    /// Translates an incoming OS `AccessKit` [`accesskit::ActionRequest`] into an engine
    /// [`crate::accesskit_bridge::UiA11yActionEvent`] using the active bridge snapshot.
    #[must_use]
    pub fn translate_a11y_action_request(
        &self,
        request: &accesskit::ActionRequest,
    ) -> Option<crate::accesskit_bridge::UiA11yActionEvent> {
        self.accesskit_bridge.translate_action_request(request)
    }

    /// Manually advances Switch-Access focus to the next interactive target and returns it.
    pub fn step_switch_access_next(&mut self) -> Option<Entity> {
        let bits = self.switch_scanner_mut().step_next()?;
        let next = self.find_entity_by_bits_in_canvases(bits);
        if next.is_some() {
            self.set_focused_entity_for_player(ae_ui_flow::LocalPlayerId(0), next);
        }
        next
    }

    /// Manually moves Switch-Access focus to the previous interactive target and returns it.
    pub fn step_switch_access_prev(&mut self) -> Option<Entity> {
        let bits = self.switch_scanner_mut().step_prev()?;
        let prev = self.find_entity_by_bits_in_canvases(bits);
        if prev.is_some() {
            self.set_focused_entity_for_player(ae_ui_flow::LocalPlayerId(0), prev);
        }
        prev
    }

    /// Returns the entity currently highlighted by Switch-Access scanning, if any.
    #[must_use]
    pub fn switch_access_active_entity(&self) -> Option<Entity> {
        let bits = self.switch_scanner_ref().current_target()?;
        self.find_entity_by_bits_in_canvases(bits)
    }

    /// Configures OpenType feature overrides (`liga`, `tnum`, `smcp`, etc.) on the renderer.
    pub fn set_opentype_features(&mut self, features: ae_ui_core::UiOpenTypeFeatureSet) {
        self.renderer.set_opentype_features(features);
    }

    /// Configures the default variable-font weight axis (`100..=900`) on the renderer.
    pub fn set_default_weight(&mut self, weight: u16) {
        self.renderer.set_default_weight(weight);
    }

    /// Drains clicked `<a href=...>` hyperlink events as `(entity, href, player_index)`.
    pub fn drain_clicked_links(&mut self) -> Vec<(Entity, String, u8)> {
        self.input_state.drain_clicked_links()
    }

    fn find_entity_by_bits_in_canvases(&self, target_bits: u64) -> Option<Entity> {
        self.canvas_order.iter().find_map(|&(_, _, canvas_ent, _)| {
            self.input_state.layout_for(canvas_ent).and_then(|layout| {
                layout
                    .ordered_entities()
                    .iter()
                    .copied()
                    .find(|ent| ent.to_bits().get() == target_bits)
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_plugin_api::{UiButton, UiCheckbox, UiSlider, UiTextInput};

    #[test]
    fn disabled_canvas_group_propagates_to_passive_children_respecting_ignore_parent() {
        let mut world = World::new();
        let disabled_root = world.spawn((
            UiElement::default(),
            UiCanvasGroup {
                interactable: false,
                ..UiCanvasGroup::default()
            },
        ));
        let passive_btn = world.spawn((
            Parent(disabled_root),
            UiElement::default(),
            UiButton::new("Passive"),
        ));
        let override_group = world.spawn((
            Parent(disabled_root),
            UiElement::default(),
            UiCanvasGroup {
                interactable: true,
                ignore_parent_groups: true,
                ..UiCanvasGroup::default()
            },
        ));
        let enabled_btn = world.spawn((
            Parent(override_group),
            UiElement::default(),
            UiButton::new("Enabled"),
        ));

        let mut states = BTreeMap::new();
        populate_interaction_states(&mut states, &world, None, None, &BTreeMap::new());
        assert!(states.get(&passive_btn).is_some_and(|s| s.disabled));
        assert!(!states.get(&enabled_btn).is_some_and(|s| s.disabled));
    }

    #[test]
    fn accesskit_fallback_semantics_reflects_widget_is_enabled_flag() {
        let mut world = World::new();
        let cb = world.spawn((UiCheckbox {
            is_enabled: false,
            ..UiCheckbox::default()
        },));
        let sl = world.spawn((UiSlider {
            is_enabled: false,
            ..UiSlider::default()
        },));
        let ti = world.spawn((UiTextInput {
            is_enabled: false,
            ..UiTextInput::default()
        },));
        let empty_reg = ae_ui_core::UiWidgetRegistry::new();
        for ent in [cb, sl, ti] {
            let ctx = ae_ui_core::UiWidgetContext::new(ent, &world).with_interactable(true);
            let sem =
                crate::accesskit_bridge::resolve_entity_semantics(&world, ent, &ctx, &empty_reg);
            assert!(sem.disabled);
        }
    }
}
