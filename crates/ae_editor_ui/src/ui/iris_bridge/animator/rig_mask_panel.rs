// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Clip Override Table, Skeleton JointMask & RigAvatar Humanoid Editor
//!
//! Provides two focused sub-views cleanly without `let` statements:
//! 1. **Overrides (`ClipOverrideTable`)**: Maps logical controller `ClipSlotAsset`s to variant
//!    clip asset GUIDs (`AnimatorOverrideAsset`) without duplicating state-machine topology.
//! 2. **Rig & Masks**: Hierarchical `Skeleton` tree inspector, per-bone `[0..1]` `JointMask`
//!    sliders alongside `JointMask::from_subtree`, and data-driven `HumanoidBoneRole` -> joint
//!    mapping updating `RigAvatar::from_mappings` and live `root_scale` preview.

use super::layers_params::section_card_style;
use super::types::{AnimatorPanelState, AnimatorUiAction, HUMANOID_MAPPING_ROLES, indexed_tag};
use crate::ui::iris_bridge::ui_designer::panes::splitter::{
    PaneSplitterSpec, emit_vertical_pane_splitter_for_panel,
};
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_animation::{HumanoidBoneRole, JointMask, RigBoneMapping, Skeleton};
use ae_animator::{ClipOverrideEntry, StableClipId};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

/// Renders the `ClipOverrideTable` (`AnimatorOverrideAsset`) editor tab cleanly without `let`.
pub fn build_overrides_view(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.container_tagged(
        "AnimatorOverridesView",
        Style::new()
            .flex_grow(1.0)
            .flex_col()
            .gap(8.0)
            .padding(8.0)
            .background(scope.theme().panel_bg),
        WidgetRole::Default,
        indexed_tag("animator.overrides.root", 1),
        |outer| {
            outer.container(
                section_card_style(outer.theme()).flex_grow(1.0).min_height(0.0),
                |panel| {
            panel.row(|r| {
                r.heading("Clip Override Table");
                r.empty_box(Style::new().flex_grow(1.0));
                r.add(
                    Button::new("Apply Overrides Live")
                        .fill(Color::rgba(
                            r.theme().success.r,
                            r.theme().success.g,
                            r.theme().success.b,
                            0.22,
                        ))
                        .text_color(r.theme().success)
                        .tag(indexed_tag("animator.overrides.apply", 1)),
                )
                .on_click(|| {
                    state.override_asset.base_controller_guid = state.controller.guid;
                    action_bus.emit(EngineUiAction::Animator(
                        AnimatorUiAction::SyncOverrideAsset {
                            override_guid: ae_plugin_api::AssetGuid::from_raw(u128::from(
                                state.controller.guid ^ 0x00FF_0001,
                            )),
                            base_controller_guid: ae_plugin_api::AssetGuid::from_raw(u128::from(
                                state.controller.guid,
                            )),
                            asset: Box::new(state.override_asset.clone()),
                        },
                    ));
                    notifier.tag_redraw(PanelId::Animator);
                });
            });

            panel.card_description(
                "Assign variant animation clip GUIDs per logical ClipSlot without duplicating the controller graph.",
            );
            panel.divider_themed();

            panel.when(state.controller.clip_slots.is_empty(), |s| {
                s.empty_notice("OverridesNoSlots", "Controller declares no logical clip slots.");
            });

            ScrollAreaView::new("AnimatorOverridesScroll")
                .scroll_key(indexed_tag("animator.overrides.scroll", 1))
                .show_scrolled(panel, |list| {
                    (0..state.controller.clip_slots.len()).for_each(|slot_idx| {
                        list.with_id(slot_idx as u64 + 1000, |row_s| {
                            render_override_slot_row(row_s, state, slot_idx, notifier);
                        });
                    });
                });
                },
            );
        },
    );
}

fn airy_row_style() -> Style {
    Style::new()
        .flex_row()
        .align_items(AlignItems::Center)
        .gap(12.0)
        .min_height(32.0)
        .padding_insets(Insets::new(5.0, 10.0, 5.0, 10.0))
        .margin_insets(Insets::new(0.0, 0.0, 4.0, 0.0))
        .border_radius(5.0)
        .background(Color::rgba(1.0, 1.0, 1.0, 0.025))
        .border(1.0, Color::rgba(1.0, 1.0, 1.0, 0.04))
}

fn role_group_card_style(theme: Theme) -> Style {
    Style::new()
        .flex_col()
        .gap(2.0)
        .max_width(560.0)
        .padding(10.0)
        .margin_insets(Insets::new(0.0, 0.0, 10.0, 0.0))
        .border_radius(6.0)
        .background(Color::rgba(0.0, 0.0, 0.0, 0.16))
        .border(1.0, theme.card_border)
}

fn render_override_slot_row(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    slot_idx: usize,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.container(airy_row_style().max_width(680.0), |r| {
        r.label_fixed(
            state.controller.clip_slots[slot_idx].name.as_str(),
            11.0,
            r.theme().text_primary,
            160.0,
            TextAlign::Left,
        );
        r.label_fixed(
            format!(
                "Default: #{}",
                state.controller.clip_slots[slot_idx].default_clip_asset_guid
            ),
            11.0,
            r.theme().text_muted,
            150.0,
            TextAlign::Left,
        );
        r.edit_snapshot(
            &find_override_guid(state, state.controller.clip_slots[slot_idx].guid),
            |s, draft| {
                s.prop_i64("Override GUID", draft, 0..=i64::MAX);
            },
            |_old, next| {
                set_override_guid(
                    state,
                    state.controller.clip_slots[slot_idx].guid,
                    next.max(0) as u64,
                );
                notifier.tag_redraw(PanelId::Animator);
            },
        );
    });
}

fn find_override_guid(state: &AnimatorPanelState, slot_guid: StableClipId) -> i64 {
    state
        .override_asset
        .overrides
        .iter()
        .find(|o| o.clip_slot_guid == slot_guid)
        .map_or(0, |o| {
            o.override_clip_asset_guid.min(i64::MAX as u64) as i64
        })
}

fn set_override_guid(state: &mut AnimatorPanelState, slot_guid: StableClipId, next_guid: u64) {
    if next_guid == 0 {
        state
            .override_asset
            .overrides
            .retain(|o| o.clip_slot_guid != slot_guid);
        return;
    }
    match state
        .override_asset
        .overrides
        .iter_mut()
        .find(|o| o.clip_slot_guid == slot_guid)
    {
        Some(existing) => existing.override_clip_asset_guid = next_guid,
        None => state.override_asset.overrides.push(ClipOverrideEntry {
            clip_slot_guid: slot_guid,
            override_clip_asset_guid: next_guid,
        }),
    }
}

/// Renders the `Skeleton Tree`, `JointMask` weights, and `RigAvatar` humanoid role editor.
pub fn build_rig_mask_view(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.container_named(
        "AnimatorRigMaskBody",
        Style::new()
            .flex_row()
            .flex_grow(1.0)
            .min_height(0.0)
            .min_width(0.0)
            .padding(8.0)
            .gap(4.0)
            .background(scope.theme().panel_bg),
        |columns| {
            render_joint_mask_column(columns, state, notifier);
            emit_vertical_pane_splitter_for_panel(
                columns,
                PaneSplitterSpec {
                    name: "AnimatorRigMaskSplitter",
                    tag: indexed_tag("animator.splitter.rig_mask", 1),
                    min_width: 280.0,
                    max_width: 760.0,
                    grow_on_left_drag: false,
                    panel_id: PanelId::Animator,
                },
                &mut state.rig_mask_left_width,
                notifier,
            );
            render_rig_avatar_column(columns, state, notifier);
        },
    );
}

fn render_joint_mask_column(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.container_tagged(
        "AnimatorJointMaskCol",
        section_card_style(scope.theme())
            .width(state.rig_mask_left_width)
            .flex_shrink(0.0)
            .min_width(0.0)
            .min_height(0.0)
            .clip_children(true),
        WidgetRole::Default,
        indexed_tag("animator.mask.col", 1),
        |panel| {
            panel.row(|r| {
                r.heading("Skeleton Tree & JointMask");
                r.empty_box(Style::new().flex_grow(1.0));
                r.add(ToolbarButton::new("+ Mask").tag(indexed_tag("animator.mask.add", 1)))
                    .on_click(|| {
                        state.joint_masks.push((
                            format!("Mask_{}", state.joint_masks.len()),
                            JointMask::uniform(state.active_skeleton.len(), 1.0),
                        ));
                        state.selected_mask_idx = state.joint_masks.len() - 1;
                        notifier.tag_redraw(PanelId::Animator);
                    });
            });

            panel.row(|r| {
                (0..state.joint_masks.len()).for_each(|m_idx| {
                    r.add(
                        ToolbarButton::new(state.joint_masks[m_idx].0.as_str())
                            .active(state.selected_mask_idx == m_idx)
                            .tag(indexed_tag("animator.mask.select", m_idx as u64)),
                    )
                    .on_click(|| {
                        state.selected_mask_idx = m_idx;
                        notifier.tag_redraw(PanelId::Animator);
                    });
                });
            });

            panel.divider_themed();

            panel.when(state.active_skeleton.is_empty(), |s| {
                s.empty_notice("EmptySkeleton", "No skeleton joints present.");
            });

            panel.container(
                Style::new()
                    .flex_row()
                    .align_items(AlignItems::Center)
                    .gap(12.0)
                    .padding_insets(Insets::new(2.0, 10.0, 6.0, 10.0)),
                |hdr| {
                    hdr.label_fixed(
                        "Joint",
                        10.0,
                        hdr.theme().text_muted,
                        100.0,
                        TextAlign::Left,
                    );
                    hdr.empty_box(Style::new().flex_grow(1.0));
                    hdr.label_fixed(
                        "Weight",
                        10.0,
                        hdr.theme().text_muted,
                        72.0,
                        TextAlign::Center,
                    );
                    hdr.label_fixed(
                        "Action",
                        10.0,
                        hdr.theme().text_muted,
                        60.0,
                        TextAlign::Center,
                    );
                },
            );

            ScrollAreaView::new("AnimatorSkeletonScroll")
                .scroll_key(indexed_tag("animator.skeleton.scroll", 1))
                .show_scrolled(panel, |list| {
                    (0..state.active_skeleton.len()).for_each(|j_idx| {
                        list.with_id(j_idx as u64 + 1200, |row_s| {
                            render_skeleton_joint_row(row_s, state, j_idx, notifier);
                        });
                    });
                });
        },
    );
}

fn joint_depth(skeleton: &Skeleton, mut idx: usize) -> usize {
    [0usize; 1]
        .into_iter()
        .map(|_| {
            std::iter::from_fn(|| {
                skeleton
                    .joints
                    .get(idx)
                    .and_then(|j| j.parent_index)
                    .inspect(|&p| {
                        idx = p;
                    })
            })
            .take(16)
            .count()
        })
        .next()
        .unwrap_or(0)
}

fn render_skeleton_joint_row(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    j_idx: usize,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.container(airy_row_style(), |r| {
        r.empty_box(
            Style::new()
                .width((joint_depth(&state.active_skeleton, j_idx) as f32) * 14.0)
                .flex_shrink(0.0),
        );
        r.add(
            ToolbarButton::new(state.active_skeleton.joints[j_idx].name.as_str())
                .active(state.selected_joint_idx == Some(j_idx))
                .tag(indexed_tag("animator.joint.select", j_idx as u64)),
        )
        .on_click(|| {
            state.selected_joint_idx = Some(j_idx);
            notifier.tag_redraw(PanelId::Animator);
        });
        r.empty_box(Style::new().flex_grow(1.0));
        r.when(state.selected_mask_idx < state.joint_masks.len(), |ms| {
            ms.container(
                Style::new()
                    .width(72.0)
                    .flex_shrink(0.0)
                    .align_items(AlignItems::Center),
                |ws| {
                    ensure_mask_len(
                        &mut state.joint_masks[state.selected_mask_idx].1,
                        state.active_skeleton.len(),
                    );
                    ws.prop_f32_styled(
                        "",
                        &mut state.joint_masks[state.selected_mask_idx].1.weights[j_idx],
                        0.0..=1.0,
                        0.02,
                        Some(0.0),
                        Some(72.0),
                    )
                    .on_change(|_| {
                        state.joint_masks[state.selected_mask_idx].1.weights[j_idx] =
                            state.joint_masks[state.selected_mask_idx].1.weights[j_idx]
                                .clamp(0.0, 1.0);
                        notifier.tag_redraw(PanelId::Animator);
                    });
                },
            );
            ms.add(
                ToolbarButton::new("Subtree")
                    .tag(indexed_tag("animator.joint.subtree", j_idx as u64))
                    .tooltip("Set recursive child subtree weights to 1.0"),
            )
            .on_click(|| {
                state.joint_masks[state.selected_mask_idx].1 =
                    JointMask::from_subtree(&state.active_skeleton, j_idx, 1.0);
                notifier.tag_redraw(PanelId::Animator);
            });
        });
    });
}

fn ensure_mask_len(mask: &mut JointMask, len: usize) {
    if mask.weights.len() < len {
        mask.weights.resize(len, 0.0);
    }
}

fn render_rig_avatar_column(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.container_tagged(
        "AnimatorRigAvatarCol",
        section_card_style(scope.theme())
            .flex_grow(1.0)
            .min_width(280.0)
            .min_height(0.0)
            .clip_children(true),
        WidgetRole::Default,
        indexed_tag("animator.rig.col", 1),
        |panel| {
            panel.row(|r| {
                r.heading("RigAvatar Humanoid Mapper");
                r.empty_box(Style::new().flex_grow(1.0));
                r.when_some(state.rig_avatar.as_ref(), |rs, avatar| {
                    rs.status_badge(
                        format!(
                            "HipsY {:.2}m ({} roles)",
                            avatar.hips_rest_height,
                            avatar.mappings.len()
                        ),
                        rs.theme().success,
                    );
                });
            });

            panel.card_description(
                "Bind explicit HumanoidBoneRole slots to skeleton joint indices (zero name heuristics).",
            );
            panel.divider_themed();

            ScrollAreaView::new("AnimatorRigAvatarScroll")
                .scroll_key(indexed_tag("animator.rig.scroll", 1))
                .show_scrolled(panel, |list| {
                    render_role_group_card(list, "Core & Torso", 0..6, state, notifier);
                    render_role_group_card(list, "Arms & Hands", 6..12, state, notifier);
                    render_role_group_card(list, "Legs & Feet", 12..15, state, notifier);
                });
        },
    );
}

fn render_role_group_card(
    scope: &mut UiScope<'_>,
    title: &'static str,
    range: std::ops::Range<usize>,
    state: &mut AnimatorPanelState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.container(role_group_card_style(scope.theme()), |group| {
        group.subheading(title);
        group.container(
            Style::new()
                .flex_row()
                .align_items(AlignItems::Center)
                .gap(12.0)
                .padding_insets(Insets::new(2.0, 10.0, 6.0, 10.0)),
            |hdr| {
                hdr.label_fixed("Role", 10.0, hdr.theme().text_muted, 140.0, TextAlign::Left);
                hdr.label_styled_passive(
                    "BoundJointHdr",
                    "Bound Joint",
                    10.0,
                    hdr.theme().text_muted,
                    TextAlign::Left,
                    Style::new().flex_grow(1.0).min_width(0.0),
                );
                hdr.label_fixed(
                    "Action",
                    10.0,
                    hdr.theme().text_muted,
                    64.0,
                    TextAlign::Right,
                );
            },
        );
        HUMANOID_MAPPING_ROLES
            .iter()
            .enumerate()
            .skip(range.start)
            .take(range.len())
            .for_each(|(r_idx, &(role, label))| {
                group.with_id(r_idx as u64 + 1500, |rs| {
                    render_humanoid_role_row(rs, state, r_idx, role, label, notifier);
                });
            });
    });
}

fn render_humanoid_role_row(
    scope: &mut UiScope<'_>,
    state: &mut AnimatorPanelState,
    r_idx: usize,
    role: HumanoidBoneRole,
    label: &str,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.container(airy_row_style(), |r| {
        r.label_fixed(label, 11.0, Color::WHITE, 140.0, TextAlign::Left);
        r.container(Style::new().flex_grow(1.0).min_width(0.0), |js| {
            js.add(
                ToolbarButton::new(find_mapped_joint_name(state, role).unwrap_or("Unmapped"))
                    .active(find_mapped_joint_name(state, role).is_some())
                    .tag(indexed_tag("animator.rig.cycle_joint", r_idx as u64)),
            )
            .on_click(|| {
                cycle_role_joint_binding(state, role);
                notifier.tag_redraw(PanelId::Animator);
            });
        });
        r.when_some(state.selected_joint_idx, |bs, j_idx| {
            bs.add(
                ToolbarButton::new("Bind Sel")
                    .tag(indexed_tag("animator.rig.bind_sel", r_idx as u64))
                    .tooltip("Bind selected Skeleton Tree joint to this role"),
            )
            .on_click(|| {
                set_role_joint_binding(state, role, Some(j_idx));
                notifier.tag_redraw(PanelId::Animator);
            });
        });
    });
}

fn find_mapped_joint_name(state: &AnimatorPanelState, role: HumanoidBoneRole) -> Option<&str> {
    state
        .rig_mappings
        .iter()
        .find(|m| m.role == role)
        .and_then(|m| state.active_skeleton.joints.get(m.joint_index))
        .map(|j| j.name.as_str())
}

fn cycle_role_joint_binding(state: &mut AnimatorPanelState, role: HumanoidBoneRole) {
    if state.active_skeleton.is_empty() {
        return;
    }
    set_role_joint_binding(
        state,
        role,
        match state
            .rig_mappings
            .iter()
            .find(|m| m.role == role)
            .map(|m| m.joint_index)
        {
            None => Some(0),
            Some(idx) if idx + 1 < state.active_skeleton.len() => Some(idx + 1),
            Some(_) => None,
        },
    );
}

fn set_role_joint_binding(
    state: &mut AnimatorPanelState,
    role: HumanoidBoneRole,
    joint_idx: Option<usize>,
) {
    state.rig_mappings.retain(|m| m.role != role);
    joint_idx
        .filter(|&j| j < state.active_skeleton.len())
        .into_iter()
        .for_each(|j| state.rig_mappings.push(RigBoneMapping::new(role, j)));
    state.rebuild_rig_avatar();
}
