// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Hot-reload applier decoding `.aeuitheme`, `.aeuistyle`, and `.aeuitree` `AETP` payloads
//! onto a live ECS [`World`] and [`UiRuntimeState`].

use ae_app::simulation_host::ui::UiRuntimeState;
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    EntityGuid, Name, Parent, UiAssetHeader, UiAssetKind, UiDirtyFlags, UiElement,
};
use ae_ui::core::dirty::DirtyReason;
use ae_ui::core::live_push::UiLivePushPayload;
use ae_ui::core::reflection::UiPropWriteOutcome;
use ae_ui::reactive::style::UiStyleRef;
use ae_ui::reactive::template::UiTemplateNodeSnapshot;
use ae_ui::reactive::{UiLocaleAsset, UiStyleSheetAsset, UiThemeAsset};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

/// UI asset category applied from an incoming `AETP` live-push frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LivePushApplyKind {
    /// `.aeuitheme` design token preset update.
    Theme,
    /// `.aeuistyle` stylesheet cascade rule update.
    StyleSheet,
    /// `.aeuiloc` localization string table update.
    Localization,
    /// `.aeuitree` UI node hierarchy update.
    Tree,
}

/// Summary returned after applying one validated `AETP` payload to runtime state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LivePushApplyOutcome {
    /// Asset category decoded from [`UiLivePushPayload::virtual_path`].
    pub kind: LivePushApplyKind,
    /// Virtual asset path carried by the incoming payload.
    pub virtual_path: String,
    /// Number of ECS entities spawned or updated by this hot reload.
    pub updated_entities: usize,
}

#[derive(Debug, Deserialize)]
struct LiveUiTreeDocument {
    header: UiAssetHeader,
    name: String,
    root_node_guid: EntityGuid,
    nodes: Vec<UiTemplateNodeSnapshot>,
}

/// Decodes and hot-reloads one [`UiLivePushPayload`] (`.aeuitheme`, `.aeuistyle`, or
/// `.aeuitree`) onto `world` and `ui_runtime`.
///
/// Unsupported extensions, invalid headers, or malformed JSON return an error without
/// mutating live runtime state.
pub fn apply_live_push_payload(
    world: &mut World,
    ui_runtime: &mut UiRuntimeState,
    payload: &UiLivePushPayload,
) -> Result<LivePushApplyOutcome, String> {
    let ext = Path::new(&payload.virtual_path)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .ok_or_else(|| {
            format!(
                "Live push payload '{}' lacks a file extension",
                payload.virtual_path
            )
        })?;
    match ext.as_str() {
        "aeuitheme" => apply_theme_payload(world, ui_runtime, payload),
        "aeuistyle" => apply_stylesheet_payload(world, ui_runtime, payload),
        "aeuiloc" => apply_locale_payload(world, ui_runtime, payload),
        "aeuitree" => apply_tree_payload(world, ui_runtime, payload),
        other => Err(format!("Unsupported live push asset extension '.{other}'")),
    }
}

fn apply_theme_payload(
    world: &mut World,
    ui_runtime: &mut UiRuntimeState,
    payload: &UiLivePushPayload,
) -> Result<LivePushApplyOutcome, String> {
    let upgraded = ae_ui::reactive::UiAssetMigrator::upgrade_json_str_if_header_present(
        &payload.body_json,
        Some(ae_plugin_api::UiAssetKind::Theme),
    )
    .map_err(|err| format!("Failed to migrate .aeuitheme live push: {err}"))?;
    let theme = UiThemeAsset::from_json_str(&upgraded)
        .map_err(|err| format!("Invalid .aeuitheme live push: {err}"))?;
    ui_runtime.register_theme(theme.clone());
    ui_runtime
        .style_engine
        .set_theme(theme)
        .map_err(|err| format!("Failed to activate live pushed theme: {err}"))?;
    let dir = ae_ui::core::layout_solver::resolve_primary_canvas_direction(world);
    let report = ui_runtime.style_engine.apply_cascade_to_world(
        world,
        &ui_runtime.widget_registry,
        Some(&mut ui_runtime.dirty_tracker),
        dir,
    );
    ui_runtime.layout_dirty = true;
    Ok(LivePushApplyOutcome {
        kind: LivePushApplyKind::Theme,
        virtual_path: payload.virtual_path.clone(),
        updated_entities: report.entities_updated,
    })
}

fn apply_stylesheet_payload(
    world: &mut World,
    ui_runtime: &mut UiRuntimeState,
    payload: &UiLivePushPayload,
) -> Result<LivePushApplyOutcome, String> {
    let upgraded = ae_ui::reactive::UiAssetMigrator::upgrade_json_str_if_header_present(
        &payload.body_json,
        Some(ae_plugin_api::UiAssetKind::Style),
    )
    .map_err(|err| format!("Failed to migrate .aeuistyle live push: {err}"))?;
    let sheet = UiStyleSheetAsset::from_json_str(&upgraded)
        .map_err(|err| format!("Invalid .aeuistyle live push: {err}"))?;
    ui_runtime
        .style_engine
        .upsert_stylesheet(sheet)
        .map_err(|err| format!("Failed to compile live pushed stylesheet: {err}"))?;
    let dir = ae_ui::core::layout_solver::resolve_primary_canvas_direction(world);
    let report = ui_runtime.style_engine.apply_cascade_to_world(
        world,
        &ui_runtime.widget_registry,
        Some(&mut ui_runtime.dirty_tracker),
        dir,
    );
    ui_runtime.layout_dirty = true;
    Ok(LivePushApplyOutcome {
        kind: LivePushApplyKind::StyleSheet,
        virtual_path: payload.virtual_path.clone(),
        updated_entities: report.entities_updated,
    })
}

fn apply_locale_payload(
    world: &mut World,
    ui_runtime: &mut UiRuntimeState,
    payload: &UiLivePushPayload,
) -> Result<LivePushApplyOutcome, String> {
    let upgraded = ae_ui::reactive::UiAssetMigrator::upgrade_json_str_if_header_present(
        &payload.body_json,
        Some(ae_plugin_api::UiAssetKind::Localization),
    )
    .map_err(|err| format!("Failed to migrate .aeuiloc live push: {err}"))?;
    let table = UiLocaleAsset::from_json_str(&upgraded)
        .map_err(|err| format!("Invalid .aeuiloc live push: {err}"))?;
    ui_runtime
        .localization
        .upsert_table(table)
        .map_err(|err| format!("Failed to upsert live pushed locale table: {err}"))?;
    let report = ui_runtime.localization.apply_to_world(
        world,
        &ui_runtime.widget_registry,
        Some(&mut ui_runtime.dirty_tracker),
    );
    ui_runtime.layout_dirty = true;
    Ok(LivePushApplyOutcome {
        kind: LivePushApplyKind::Localization,
        virtual_path: payload.virtual_path.clone(),
        updated_entities: report.entities_updated,
    })
}

fn apply_tree_payload(
    world: &mut World,
    ui_runtime: &mut UiRuntimeState,
    payload: &UiLivePushPayload,
) -> Result<LivePushApplyOutcome, String> {
    let upgraded = ae_ui::reactive::UiAssetMigrator::upgrade_json_str_if_header_present(
        &payload.body_json,
        Some(ae_plugin_api::UiAssetKind::Tree),
    )
    .map_err(|err| format!("Failed to migrate .aeuitree live push: {err}"))?;
    let doc: LiveUiTreeDocument = serde_json::from_str(&upgraded)
        .map_err(|err| format!("Invalid .aeuitree live push JSON: {err}"))?;
    doc.header
        .validate(Some(UiAssetKind::Tree))
        .map_err(|err| format!("Invalid .aeuitree header: {err}"))?;
    if !doc.nodes.iter().any(|n| n.guid == doc.root_node_guid) {
        return Err(format!(
            "Missing root_node_guid {} in .aeuitree '{}'",
            doc.root_node_guid.0, doc.name
        ));
    }

    let mut guid_map: BTreeMap<EntityGuid, Entity> = world
        .query::<(Entity, &EntityGuid)>()
        .iter()
        .map(|(ent, guid)| (*guid, ent))
        .collect();

    let mut updated_entities = 0usize;
    for node in &doc.nodes {
        let ent = if let Some(&existing) = guid_map.get(&node.guid) {
            existing
        } else {
            let spawned = world.spawn((
                UiElement::default(),
                EntityGuid(node.guid.0),
                Name(node.name.clone()),
            ));
            guid_map.insert(node.guid, spawned);
            updated_entities += 1;
            spawned
        };
        if let Some(slot) = &node.slot {
            let _ = world.insert_one(ent, slot.clone());
        }
        let mut node_changed = false;
        for (comp_name, props) in &node.components {
            if let Ok(true) = ui_runtime
                .widget_registry
                .ensure_component(world, ent, comp_name)
                && matches!(
                    comp_name.as_str(),
                    "UiPanel" | "UiText" | "UiButton" | "UiImage"
                )
            {
                let _ = world.insert_one(ent, UiStyleRef::new(comp_name.as_str()));
            }
            for (prop_name, prop_val) in props {
                if let Ok(UiPropWriteOutcome::Changed {
                    dirty_flags,
                    dirty_reason,
                }) = ui_runtime.widget_registry.set_prop(
                    world,
                    ent,
                    comp_name,
                    prop_name,
                    prop_val.clone(),
                ) {
                    let _ =
                        ui_runtime
                            .dirty_tracker
                            .mark_dirty(world, ent, dirty_flags, dirty_reason);
                    node_changed = true;
                }
            }
        }
        if node_changed {
            updated_entities += 1;
        }
    }

    for node in &doc.nodes {
        if let (Some(&child), Some(parent_guid)) = (guid_map.get(&node.guid), node.parent_guid)
            && let Some(&parent) = guid_map.get(&parent_guid)
            && world.get_copied::<Parent>(child).ok().map(|p| p.0) != Some(parent)
        {
            let _ = world.insert_one(child, Parent(parent));
            let _ = ui_runtime.dirty_tracker.mark_dirty(
                world,
                child,
                UiDirtyFlags {
                    layout_dirty: true,
                    paint_dirty: true,
                    ..Default::default()
                },
                DirtyReason::HierarchyChanged,
            );
        }
    }
    ui_runtime.layout_dirty = true;
    Ok(LivePushApplyOutcome {
        kind: LivePushApplyKind::Tree,
        virtual_path: payload.virtual_path.clone(),
        updated_entities,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_plugin_api::UiText;
    use ae_ui::core::live_push::{encode_live_push_frame, write_live_push_frame_to};
    use ae_ui::core::reflection::UiPropertyValue;
    use ae_ui::reactive::style::{
        UiStyleDeclValue, UiStyleProperty, UiStyleRule, UiStyleRuleDecl, UiTokenValue,
    };
    use std::net::TcpStream;

    #[test]
    fn test_live_push_loopback_applies_theme_style_tree_and_rejects_bad_payload() {
        let mut receiver =
            crate::live_push::TcpLivePushReceiver::bind("127.0.0.1:0").expect("bind receiver");
        let addr = receiver.local_addr();

        let mut world = World::new();
        let mut ui_rt = UiRuntimeState::new();
        let root_guid = EntityGuid(0xA001);
        let text_guid = EntityGuid(0xA002);
        let text_ent = world.spawn((
            UiElement::default(),
            root_guid,
            UiText {
                text: "Old".to_owned(),
                ..UiText::default()
            },
            UiStyleRef::new("UiText").with_class("title"),
        ));

        let mut theme = UiThemeAsset::light_default();
        theme.theme_id = "live_light".to_owned();
        let theme_json = theme.to_pretty_json().expect("theme json");

        let mut sheet = UiStyleSheetAsset::new("live_sheet");
        sheet.rules.push(UiStyleRule {
            selector: ".title".to_owned(),
            declarations: vec![UiStyleRuleDecl {
                property: UiStyleProperty::FontSize,
                value: UiStyleDeclValue::Literal(UiTokenValue::Float(24.0)),
            }],
        });
        let sheet_json = sheet.to_pretty_json().expect("sheet json");

        let tree_json = serde_json::json!({
            "header": UiAssetHeader::new(UiAssetKind::Tree),
            "name": "hud",
            "root_node_guid": root_guid,
            "nodes": [
                {
                    "guid": root_guid,
                    "parent_guid": null,
                    "name": "Root",
                    "components": {}
                },
                {
                    "guid": text_guid,
                    "parent_guid": root_guid,
                    "name": "Label",
                    "components": {
                        "UiText": { "text": UiPropertyValue::Text("Live!".to_owned()) }
                    }
                }
            ]
        })
        .to_string();

        let payloads = [
            UiLivePushPayload {
                revision: 1,
                virtual_path: "Content/ui/live.aeuitheme".to_owned(),
                body_json: theme_json,
            },
            UiLivePushPayload {
                revision: 2,
                virtual_path: "Content/ui/live.aeuistyle".to_owned(),
                body_json: sheet_json,
            },
            UiLivePushPayload {
                revision: 3,
                virtual_path: "Content/ui/hud.aeuitree".to_owned(),
                body_json: tree_json,
            },
        ];

        for p in &payloads {
            let frame = encode_live_push_frame(p).expect("encode");
            let mut client = TcpStream::connect(addr).expect("connect");
            write_live_push_frame_to(&mut client, &frame).expect("send");
        }

        let mut received = Vec::new();
        for _ in 0..2000 {
            receiver.poll_incoming();
            received.extend(receiver.drain_payloads());
            if received.len() == payloads.len() {
                break;
            }
            std::thread::yield_now();
        }
        assert_eq!(received.len(), 3);

        let r0 = apply_live_push_payload(&mut world, &mut ui_rt, &received[0]).expect("theme ok");
        assert_eq!(r0.kind, LivePushApplyKind::Theme);
        assert_eq!(ui_rt.style_engine.theme().theme_id, "live_light");

        let r1 = apply_live_push_payload(&mut world, &mut ui_rt, &received[1]).expect("style ok");
        assert_eq!(r1.kind, LivePushApplyKind::StyleSheet);
        assert!(
            (world
                .inspect::<UiText, _>(text_ent, |t| t.font_size)
                .expect("font_size")
                - 24.0)
                .abs()
                < 1e-4
        );

        let r2 = apply_live_push_payload(&mut world, &mut ui_rt, &received[2]).expect("tree ok");
        assert_eq!(r2.kind, LivePushApplyKind::Tree);
        let spawned_label = world
            .query::<(Entity, &EntityGuid)>()
            .iter()
            .find_map(|(e, g)| (*g == text_guid).then_some(e))
            .expect("spawned label");
        assert_eq!(
            world
                .get_cloned::<UiText>(spawned_label)
                .expect("UiText")
                .text,
            "Live!"
        );

        // Negative cases: unsupported extension and malformed JSON rejected without mutation.
        let bad_ext = UiLivePushPayload {
            revision: 4,
            virtual_path: "Content/ui/bad.unknown".to_owned(),
            body_json: "{}".to_owned(),
        };
        assert!(apply_live_push_payload(&mut world, &mut ui_rt, &bad_ext).is_err());

        let bad_json = UiLivePushPayload {
            revision: 5,
            virtual_path: "Content/ui/bad.aeuitree".to_owned(),
            body_json: "{not valid".to_owned(),
        };
        assert!(apply_live_push_payload(&mut world, &mut ui_rt, &bad_json).is_err());
    }
}
