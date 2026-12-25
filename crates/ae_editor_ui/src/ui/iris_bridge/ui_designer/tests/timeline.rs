// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! UI integration tests for the declarative `.aeuianim` timeline & curve editor pane.

use super::super::*;
use crate::ui::panel_layout::PanelId;
use ae_plugin_api::{EntityGuid, UiElement};
use ae_uidesign::UiEasing;
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

pub(super) struct DesignerTestHarness {
    pub(super) tree: UiTree,
    pub(super) root: WidgetId,
    pub(super) state: UiDesignerState,
    pub(super) designer: UiDesignerPanelState,
    pub(super) bus: ActionBus<crate::ui::types::EngineUiAction>,
    pub(super) notifier: DeferredNotifier<PanelId>,
}

impl DesignerTestHarness {
    pub(super) fn new() -> Self {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root node creation must succeed");
        Self {
            tree,
            root,
            state: UiDesignerState::default(),
            designer: UiDesignerPanelState::default(),
            bus: ActionBus::new(),
            notifier: DeferredNotifier::new(),
        }
    }

    pub(super) fn click_and_render(
        &mut self,
        tag: u64,
        world: &ae_ecs::World,
        selected: &[ae_ecs::Entity],
    ) {
        self.tree.event_state.frame_clicked_tag = Some(tag);
        let _ = self.tree.clear_children(self.root);
        UiScope::new(&mut self.tree, self.root)
            .panel("UiDesignerHost")
            .bounds(Rect::new(0.0, 0.0, 1280.0, 800.0))
            .show(|p| {
                build_ui_designer_panel(
                    p,
                    world,
                    selected,
                    &mut self.state,
                    &mut self.designer,
                    &mut self.bus,
                    &mut self.notifier,
                );
            });
    }
}

#[test]
fn test_anim_timeline_bind_track_add_key_easing_and_scrub() {
    let mut world = ae_ecs::World::new();
    let ent = world.spawn((UiElement::default(), EntityGuid(0xCAFE_1234)));
    let mut h = DesignerTestHarness::new();

    // Toggle timeline pane open via toolbar button.
    h.click_and_render(UI_DESIGNER_TAG_ANIM_TOGGLE_BTN, &world, &[ent]);
    assert!(h.state.anim_editor.show_panel);

    // + Track binds the selected entity's persistent EntityGuid.
    h.click_and_render(UI_DESIGNER_TAG_ANIM_ADD_TRACK, &world, &[ent]);
    assert_eq!(h.state.anim_editor.clip.tracks.len(), 1);
    assert_eq!(
        h.state.anim_editor.clip.tracks[0].target_guid,
        EntityGuid(0xCAFE_1234)
    );

    // Scrub to 0.6s and insert a keyframe via + Key.
    h.state.anim_editor.set_scrub_time(0.6);
    h.click_and_render(UI_DESIGNER_TAG_ANIM_ADD_KEY, &world, &[ent]);
    assert_eq!(h.state.anim_editor.clip.tracks[0].keyframes.len(), 2);

    // Cycle active keyframe easing (CubicOut -> CubicInOut).
    h.click_and_render(UI_DESIGNER_TAG_ANIM_EASING, &world, &[ent]);
    assert_eq!(
        h.state.anim_editor.selected_keyframe().map(|k| k.easing),
        Some(UiEasing::CubicInOut)
    );

    // Clicking Stop rewinds scrub cursor cleanly back to 0.0 and emits ApplyAnimPreview.
    h.click_and_render(UI_DESIGNER_TAG_ANIM_STOP, &world, &[ent]);
    assert_eq!(h.state.anim_editor.scrub_time_sec, 0.0);
    assert!(!h.state.anim_editor.playing);

    // Save/Open/Apply buttons emit typed UiDesignerHostAction commands.
    h.bus.drain();
    h.click_and_render(UI_DESIGNER_TAG_ANIM_APPLY, &world, &[ent]);
    h.click_and_render(UI_DESIGNER_TAG_ANIM_SAVE, &world, &[ent]);
    h.click_and_render(UI_DESIGNER_TAG_ANIM_OPEN, &world, &[ent]);
    let actions: Vec<_> = h.bus.drain().collect();
    assert!(actions.iter().any(|a| matches!(
        a,
        crate::ui::types::EngineUiAction::UiDesigner(UiDesignerHostAction::ApplyAnimPreview)
    )));
    assert!(actions.iter().any(|a| matches!(
        a,
        crate::ui::types::EngineUiAction::UiDesigner(UiDesignerHostAction::OpenSaveDialog(
            UiDesignerAssetKind::Anim
        ))
    )));
    assert!(actions.iter().any(|a| matches!(
        a,
        crate::ui::types::EngineUiAction::UiDesigner(UiDesignerHostAction::OpenLoadDialog(
            UiDesignerAssetKind::Anim
        ))
    )));

    // Live preview advances on step_preview() and writes sampled alpha onto ECS World.
    h.state.anim_editor.clip.tracks[0].keyframes.clear();
    h.state.anim_editor.set_scrub_time(0.0);
    h.state.anim_editor.upsert_keyframe(
        0,
        0.0,
        ae_uidesign::UiAnimValue::Float(1.0),
        UiEasing::Linear,
    );
    h.state.anim_editor.upsert_keyframe(
        0,
        1.0,
        ae_uidesign::UiAnimValue::Float(0.2),
        UiEasing::Linear,
    );
    h.state.anim_editor.playing = true;
    h.state.anim_editor.step_preview(0.5);
    let applied = h.state.anim_editor.apply_preview_to_world(&mut world);
    assert_eq!(applied, 1);
    let alpha = world.get_copied::<UiElement>(ent).expect("elem").alpha;
    assert!(
        (alpha - 0.6).abs() < 1e-3,
        "expected ~0.6 alpha, got {alpha}"
    );
}

#[test]
fn test_authoring_controls_events_sm_source_vm_props_style_tokens_and_locale_overrides() {
    let mut world = ae_ecs::World::new();
    let ent = world.spawn((UiElement::default(), EntityGuid(0xA1B2)));
    let mut h = DesignerTestHarness::new();

    // Timeline event marker UI adds and removes a UiAnimEventMarker.
    h.state.anim_editor.show_panel = true;
    h.designer.drafts.anim_event_name.set_text("hit");
    h.designer.drafts.anim_event_payload.set_text("sfx");
    h.click_and_render(UI_DESIGNER_TAG_ANIM_EVT_ADD, &world, &[ent]);
    assert_eq!(h.state.anim_editor.clip.events.len(), 1);
    assert_eq!(h.state.anim_editor.clip.events[0].event_name, "hit");
    h.click_and_render(UI_DESIGNER_TAG_ANIM_EVT_DEL, &world, &[ent]);
    assert!(h.state.anim_editor.clip.events.is_empty());

    // State Machine source selector cycles away from AnyState before + Edge.
    h.state.show_logic_pane = true;
    h.state.active_logic_tab = ae_uidesign::UiLogicEditorTab::StateMachine;
    h.state.state_machine_editor.selected_node_idx = Some(1);
    h.click_and_render(UI_DESIGNER_TAG_SM_EDGE_FROM, &world, &[ent]);
    assert_eq!(h.state.state_machine_editor.edge_from_node_idx, Some(0));
    let before_edges = h.state.state_machine_editor.transitions.len();
    h.click_and_render(UI_DESIGNER_TAG_SM_ADD_EDGE, &world, &[ent]);
    assert_eq!(
        h.state.state_machine_editor.transitions.len(),
        before_edges + 1
    );
    assert_eq!(
        h.state
            .state_machine_editor
            .transitions
            .last()
            .and_then(|t| t.from.as_ref()),
        Some(&ae_uidesign::UiVisualState::Normal)
    );

    // Data & Tokens tab creates $token style rule and locale asset override.
    h.state.active_logic_tab = ae_uidesign::UiLogicEditorTab::DataAndTokens;
    h.designer.drafts.style_selector.set_text("UiPanel");
    h.designer.drafts.style_value.set_text("$color.surface");
    h.click_and_render(UI_DESIGNER_TAG_STYLE_ADD_RULE, &world, &[ent]);
    assert_eq!(
        h.state.theme_loc_editor.stylesheet.rules[0].declarations[0].value,
        ae_uidesign::UiStyleDeclValue::TokenRef("color.surface".to_string())
    );
    h.click_and_render(make_style_decl_del_tag(0), &world, &[ent]);
    assert!(
        h.state.theme_loc_editor.stylesheet.rules[0]
            .declarations
            .is_empty()
    );

    h.designer.drafts.loc_ov_locale.set_text("tr-TR");
    h.designer.drafts.loc_ov_base_guid.set_text("0x10");
    h.designer.drafts.loc_ov_target_guid.set_text("0x20");
    h.click_and_render(UI_DESIGNER_TAG_LOC_OV_SET, &world, &[ent]);
    assert_eq!(
        h.state
            .theme_loc_editor
            .asset_overrides
            .resolve(ae_plugin_api::AssetGuid(0x10), "tr-TR"),
        ae_plugin_api::AssetGuid(0x20)
    );
    h.click_and_render(make_loc_ov_del_tag(0), &world, &[ent]);
    assert!(h.state.theme_loc_editor.asset_overrides.is_empty());
}
