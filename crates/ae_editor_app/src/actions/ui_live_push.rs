// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Builds and sends `.aeuitheme`, `.aeuistyle`, and `.aeuitree` `AETP` live-push payloads
//! from the active editor UI Designer and ECS world over [`TcpLivePushTransport`].

use crate::live_push_tcp::TcpLivePushTransport;
use crate::session::EditorSession;
use ae_assets::UiTreeAsset;
use ae_ecs::{Entity, World};
use ae_plugin_api::{AssetGuid, EntityGuid, Name, Parent, UiCanvas, UiSlot};
use ae_ui::reactive::template::UiTemplateNodeSnapshot;
use ae_uidesign::{UiDesignerState, UiLivePushPayload};
use std::collections::{BTreeMap, HashSet};

/// Pushes active theme, stylesheet, and (when present) primary `UiCanvas` tree over the
/// session's [`TcpLivePushTransport`]. Returns the count of transmitted payloads.
pub(crate) fn push_active_ui_to_device(engine: &mut EditorSession) -> Result<usize, String> {
    push_ui_state_to_transport(
        &mut engine.host_io.live_push,
        &mut engine.host_io.live_push_revision,
        &engine.ui.ui_designer_state,
        &engine.core.world,
    )
}

/// Encodes and transmits theme, stylesheet, and optional canvas tree payloads to `transport`.
pub(crate) fn push_ui_state_to_transport(
    transport: &mut TcpLivePushTransport,
    revision: &mut u64,
    designer_state: &UiDesignerState,
    world: &World,
) -> Result<usize, String> {
    let mut payloads = Vec::with_capacity(3);

    *revision = revision.wrapping_add(1);
    let theme_json = designer_state
        .theme_loc_editor
        .theme
        .to_pretty_json()
        .map_err(|err| format!("Failed to serialize active theme: {err}"))?;
    payloads.push(UiLivePushPayload {
        revision: *revision,
        virtual_path: "Content/ui/live.aeuitheme".to_owned(),
        body_json: theme_json,
    });

    *revision = revision.wrapping_add(1);
    let style_json = designer_state
        .theme_loc_editor
        .stylesheet
        .to_pretty_json()
        .map_err(|err| format!("Failed to serialize active stylesheet: {err}"))?;
    payloads.push(UiLivePushPayload {
        revision: *revision,
        virtual_path: "Content/ui/live.aeuistyle".to_owned(),
        body_json: style_json,
    });

    if let Some(tree) = snapshot_primary_canvas_tree(world) {
        *revision = revision.wrapping_add(1);
        let tree_json = tree.to_pretty_json()?;
        payloads.push(UiLivePushPayload {
            revision: *revision,
            virtual_path: "Content/ui/live.aeuitree".to_owned(),
            body_json: tree_json,
        });
    }

    for payload in &payloads {
        transport.push_payload(payload)?;
    }
    Ok(payloads.len())
}

/// Synchronizes the UI Designer's authored `.aeuibind` rules into `runtime_bindings` using the
/// single authoritative [`ae_ui::reactive::UiBindingAsset`] schema.
pub(crate) fn sync_designer_bindings_to_runtime(
    editor: &ae_uidesign::UiBindingEditorState,
    runtime_bindings: &mut ae_ui::reactive::UiBindingEngine,
) -> Result<usize, String> {
    let asset = ae_ui::reactive::UiBindingAsset::from_bindings(&editor.bindings);
    asset.validate()?;
    runtime_bindings.clear_bindings();
    asset
        .apply_to_engine(runtime_bindings)
        .map_err(|e| e.to_string())
}

/// Maps a [`ae_editor_ui::ui::UiDesignerAssetKind`] onto its canonical [`ae_plugin_api::UiAssetKind`]
/// header validator tag.
pub(crate) fn expected_asset_kind(
    kind: ae_editor_ui::ui::UiDesignerAssetKind,
) -> Option<ae_plugin_api::UiAssetKind> {
    use ae_editor_ui::ui::UiDesignerAssetKind;
    match kind {
        UiDesignerAssetKind::Template => Some(ae_plugin_api::UiAssetKind::Template),
        UiDesignerAssetKind::Flow => Some(ae_plugin_api::UiAssetKind::Flow),
        UiDesignerAssetKind::Anim => Some(ae_plugin_api::UiAssetKind::Animation),
        UiDesignerAssetKind::ActionGraph => Some(ae_plugin_api::UiAssetKind::ActionGraph),
        UiDesignerAssetKind::Theme => Some(ae_plugin_api::UiAssetKind::Theme),
        UiDesignerAssetKind::Style => Some(ae_plugin_api::UiAssetKind::Style),
        UiDesignerAssetKind::Locale => Some(ae_plugin_api::UiAssetKind::Localization),
        UiDesignerAssetKind::StateMachine => Some(ae_plugin_api::UiAssetKind::StateMachine),
        UiDesignerAssetKind::Binding => Some(ae_plugin_api::UiAssetKind::Binding),
    }
}

/// Persists a designer asset to `path`, records its diff summary when overwriting, and mirrors
/// `.aeuibind` rules directly into `runtime_bindings`.
pub(crate) fn save_designer_asset(
    state: &mut ae_uidesign::UiDesignerState,
    kind: ae_editor_ui::ui::UiDesignerAssetKind,
    path: &std::path::Path,
    runtime_bindings: &mut ae_ui::reactive::UiBindingEngine,
) -> Result<(), String> {
    use ae_editor_ui::ui::UiDesignerAssetKind;
    let prev = std::fs::read_to_string(path).ok();
    let res = match kind {
        UiDesignerAssetKind::Anim => state.anim_editor.save_to_path(path),
        UiDesignerAssetKind::StateMachine => state.state_machine_editor.save_to_path(path),
        UiDesignerAssetKind::ActionGraph => state.action_graph_editor.save_to_path(path),
        UiDesignerAssetKind::Theme => state.theme_loc_editor.save_theme_to_path(path),
        UiDesignerAssetKind::Style => state.theme_loc_editor.save_style_to_path(path),
        UiDesignerAssetKind::Locale => state.theme_loc_editor.save_locale_to_path(path),
        UiDesignerAssetKind::Binding => state.binding_editor.save_to_path(path),
        UiDesignerAssetKind::Template => state.template_catalog.save_selected_to_path(path),
        UiDesignerAssetKind::Flow => state.flow_prototype.save_to_path(path),
    };
    if res.is_ok() && kind == UiDesignerAssetKind::Binding {
        sync_designer_bindings_to_runtime(&state.binding_editor, runtime_bindings)?;
    }
    if res.is_ok()
        && let Some(before) = prev
        && let Ok(after) = std::fs::read_to_string(path)
    {
        state.asset_diff_preview = ae_uidesign::compute_text_diff_summary(&before, &after);
    }
    res
}

/// Validates, upgrades, and loads a designer asset from `path`, mirroring `.aeuibind` rules
/// directly into `runtime_bindings`.
pub(crate) fn load_designer_asset(
    state: &mut ae_uidesign::UiDesignerState,
    kind: ae_editor_ui::ui::UiDesignerAssetKind,
    path: &std::path::Path,
    runtime_bindings: &mut ae_ui::reactive::UiBindingEngine,
) -> Result<(), String> {
    use ae_editor_ui::ui::UiDesignerAssetKind;
    let _upgraded = ae_scene::UiAssetMigrator::validate_and_upgrade_file_if_header_present(
        path,
        expected_asset_kind(kind),
    )
    .map_err(|e| e.to_string())?;
    let res = match kind {
        UiDesignerAssetKind::Anim => state.anim_editor.load_from_path(path),
        UiDesignerAssetKind::StateMachine => state.state_machine_editor.load_from_path(path),
        UiDesignerAssetKind::ActionGraph => state.action_graph_editor.load_from_path(path),
        UiDesignerAssetKind::Theme => state.theme_loc_editor.reload_theme_from_path(path),
        UiDesignerAssetKind::Style => state.theme_loc_editor.reload_style_from_path(path),
        UiDesignerAssetKind::Locale => state.theme_loc_editor.reload_locale_from_path(path),
        UiDesignerAssetKind::Binding => state.binding_editor.load_from_path(path),
        UiDesignerAssetKind::Template => state.template_catalog.load_from_path(path),
        UiDesignerAssetKind::Flow => state.flow_prototype.load_from_path(path),
    };
    if res.is_ok() && kind == UiDesignerAssetKind::Binding {
        sync_designer_bindings_to_runtime(&state.binding_editor, runtime_bindings)?;
    }
    res
}

/// Captures the first [`UiCanvas`] hierarchy inside `world` into a portable [`UiTreeAsset`]
/// using reflected widget properties from [`ae_app::simulation_host::ui::app_ui_widget_registry`].
#[must_use]
pub(crate) fn snapshot_primary_canvas_tree(world: &World) -> Option<UiTreeAsset> {
    let mut canvases: Vec<Entity> = world
        .query::<(Entity, &UiCanvas)>()
        .iter()
        .map(|(ent, _)| ent)
        .collect();
    canvases.sort_by_key(|ent| ent.to_bits().get());
    let root_ent = canvases.into_iter().next()?;

    let mut ordered = vec![root_ent];
    let mut seen: HashSet<Entity> = HashSet::new();
    seen.insert(root_ent);
    collect_descendants(world, root_ent, &mut seen, &mut ordered);

    let guid_map: BTreeMap<Entity, EntityGuid> = ordered
        .iter()
        .copied()
        .map(|ent| (ent, stable_entity_guid(world, ent)))
        .collect();

    let registry = ae_app::simulation_host::ui::app_ui_widget_registry();
    let registered_types = registry.registered_types();
    let mut nodes = Vec::with_capacity(ordered.len());

    for ent in ordered {
        let guid = guid_map[&ent];
        let parent_guid = if ent == root_ent {
            None
        } else {
            world
                .get_copied::<Parent>(ent)
                .ok()
                .and_then(|p| guid_map.get(&p.0).copied())
        };
        let name = world
            .inspect::<Name, _>(ent, |n| n.0.clone())
            .ok()
            .unwrap_or_else(|| format!("UiNode_{}", ent.to_bits().get()));
        let mut snap = UiTemplateNodeSnapshot::new(guid, parent_guid, name);
        snap.slot = world.inspect::<UiSlot, _>(ent, Clone::clone).ok();

        for &widget_type in &registered_types {
            let Ok(descriptors) = registry.list_props(widget_type) else {
                continue;
            };
            let mut props = BTreeMap::new();
            for desc in descriptors {
                if let Ok(val) = registry.get_prop(world, ent, widget_type, desc.name) {
                    props.insert(desc.name.to_owned(), val);
                }
            }
            if !props.is_empty() {
                snap.components.insert(widget_type.to_owned(), props);
            }
        }
        nodes.push(snap);
    }

    let root_guid = guid_map[&root_ent];
    let asset_guid = AssetGuid(root_guid.0);
    Some(UiTreeAsset::new(
        asset_guid,
        "live_canvas",
        root_guid,
        nodes,
    ))
}

fn collect_descendants(
    world: &World,
    parent: Entity,
    seen: &mut HashSet<Entity>,
    out: &mut Vec<Entity>,
) {
    let mut children: Vec<Entity> = world
        .query::<(Entity, &Parent)>()
        .iter()
        .filter_map(|(ent, p)| (p.0 == parent && !seen.contains(&ent)).then_some(ent))
        .collect();
    children.sort_by_key(|ent| ent.to_bits().get());
    for child in children {
        seen.insert(child);
        out.push(child);
        collect_descendants(world, child, seen, out);
    }
}

fn stable_entity_guid(world: &World, entity: Entity) -> EntityGuid {
    world
        .get_copied::<EntityGuid>(entity)
        .unwrap_or_else(|_| EntityGuid(u128::from(entity.to_bits().get())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_plugin_api::{UiElement, UiText};
    use ae_ui::core::live_push::read_live_push_frame_from;
    use std::net::TcpListener;
    use std::time::Duration;

    #[test]
    fn test_push_ui_state_to_transport_emits_theme_style_and_tree() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        let server = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().expect("accept");
            sock.set_read_timeout(Some(Duration::from_secs(2)))
                .expect("read timeout");
            let mut frames = Vec::new();
            for _ in 0..3 {
                frames.push(read_live_push_frame_from(&mut sock).expect("read frame"));
            }
            frames
        });

        let mut world = World::new();
        let canvas = world.spawn((UiCanvas::default(), Name("HudCanvas".to_owned())));
        let _lbl = world.spawn((
            Parent(canvas),
            UiElement::default(),
            EntityGuid(0x7777),
            Name("Score".to_owned()),
            UiText {
                text: "42".to_owned(),
                ..UiText::default()
            },
        ));
        let _badge = world.spawn((
            Parent(canvas),
            UiElement::default(),
            EntityGuid(0x8888),
            Name("Badge".to_owned()),
            ae_app::simulation_host::ui::HudBadgeWidget {
                label: "LIVE".to_owned(),
                count: 9,
                ..ae_app::simulation_host::ui::HudBadgeWidget::default()
            },
        ));

        let designer = UiDesignerState::default();
        let mut transport = TcpLivePushTransport::new(addr);
        let mut rev = 0u64;
        let sent = push_ui_state_to_transport(&mut transport, &mut rev, &designer, &world)
            .expect("push state");
        assert_eq!(sent, 3);
        assert_eq!(rev, 3);

        let frames = server.join().expect("server thread");
        assert_eq!(frames[0].virtual_path, "Content/ui/live.aeuitheme");
        assert_eq!(frames[1].virtual_path, "Content/ui/live.aeuistyle");
        assert_eq!(frames[2].virtual_path, "Content/ui/live.aeuitree");
        assert!(frames[2].body_json.contains("42"));
        assert!(frames[2].body_json.contains("\"HudBadge\""));
        assert!(frames[2].body_json.contains("\"LIVE\""));
        let round_trip_tree =
            UiTreeAsset::from_json_str(&frames[2].body_json).expect("valid tree json");
        let mut spawned_world = World::new();
        let spawned = crate::actions::ui_import_export::spawn_ui_tree_into_world(
            &mut spawned_world,
            &round_trip_tree,
        );
        let spawned_badge = spawned
            .iter()
            .copied()
            .find_map(|ent| {
                spawned_world
                    .get_cloned::<ae_app::simulation_host::ui::HudBadgeWidget>(ent)
                    .ok()
            })
            .expect("HudBadgeWidget round-tripped via app_ui_widget_registry");
        assert_eq!(spawned_badge.label, "LIVE");
        assert_eq!(spawned_badge.count, 9);

        // Shared app registry supports reading and writing HudBadge (Designer/Inspector SSOT).
        let shared = ae_app::simulation_host::ui::app_ui_widget_registry();
        let badge_ent = spawned
            .into_iter()
            .find(|&e| spawned_world.has::<ae_app::simulation_host::ui::HudBadgeWidget>(e))
            .expect("badge entity");
        assert!(matches!(
            shared.set_prop(
                &mut spawned_world,
                badge_ent,
                "HudBadge",
                "count",
                ae_ui::core::reflection::UiPropertyValue::Int(12),
            ),
            Ok(ae_ui::core::reflection::UiPropWriteOutcome::Changed { .. })
        ));
        assert_eq!(
            shared
                .get_prop(&spawned_world, badge_ent, "HudBadge", "count")
                .expect("get HudBadge count"),
            ae_ui::core::reflection::UiPropertyValue::Int(12)
        );

        // Negative case: unreachable loopback port 0 deterministically fails without self-connect.
        let mut bad_transport =
            TcpLivePushTransport::new(std::net::SocketAddr::from(([127, 0, 0, 1], 0)));
        assert!(
            push_ui_state_to_transport(&mut bad_transport, &mut rev, &designer, &world).is_err()
        );
    }

    #[test]
    fn scan_vfs_templates_and_flows_catalogs_multiple_flow_assets() {
        use ae_ui::flow::{
            UiFlowAsset, UiFlowNavMode, UiFlowRoute, UiFlowTransitionSpec, UiLayerKind,
            UiScreenDescriptor,
        };
        use std::collections::BTreeMap;

        struct MemVfs(BTreeMap<String, Vec<u8>>);
        impl ae_world::VfsProvider for MemVfs {
            fn exists(&self, path: &str) -> bool {
                self.0.contains_key(path)
            }
            fn read_bytes(&self, path: &str) -> ae_world::WorldResult<Vec<u8>> {
                self.0
                    .get(path)
                    .cloned()
                    .ok_or_else(|| ae_world::WorldIoError::EntryNotFound(path.to_owned()))
            }
            fn read_aligned_bytes(
                &self,
                path: &str,
            ) -> ae_world::WorldResult<ae_world::AlignedBuffer> {
                let bytes = self.read_bytes(path)?;
                Ok(ae_world::AlignedBuffer::from_slice(&bytes))
            }
            fn list_entries(&self) -> Vec<String> {
                self.0.keys().cloned().collect()
            }
        }

        let make_flow = |screen_id: &str| -> String {
            UiFlowAsset::new(
                screen_id,
                vec![UiScreenDescriptor::new(screen_id, UiLayerKind::Menu)],
                vec![UiFlowRoute {
                    trigger: "self".to_owned(),
                    from_screen: screen_id.to_owned(),
                    to_screen: screen_id.to_owned(),
                    mode: UiFlowNavMode::Replace,
                    transition: Some(UiFlowTransitionSpec::default()),
                }],
            )
            .to_json()
            .expect("serialize flow")
        };

        let mut files = BTreeMap::new();
        files.insert(
            "ui/alpha.aeuiflow".to_owned(),
            make_flow("menu_a").into_bytes(),
        );
        files.insert(
            "ui/beta.aeuiflow".to_owned(),
            make_flow("menu_b").into_bytes(),
        );
        files.insert("ui/corrupt.aeuiflow".to_owned(), b"{not-json".to_vec());
        let vfs = MemVfs(files);

        let mut runtime = ae_app::simulation_host::ui::UiRuntimeState::new();
        let mut designer = ae_uidesign::UiDesignerState::default();
        let (tpl_count, flow_count) = crate::actions::ui_designer::scan_vfs_templates_and_flows(
            Some(&vfs),
            &mut runtime,
            &mut designer,
        );
        assert_eq!(tpl_count, 0);
        assert_eq!(flow_count, 2);
        assert_eq!(designer.flow_prototype.catalog.len(), 2);
        assert_eq!(designer.flow_prototype.flow.initial_screen, "menu_a");
        designer
            .flow_prototype
            .select_catalog_index(1)
            .expect("select beta flow");
        assert_eq!(designer.flow_prototype.flow.initial_screen, "menu_b");
        // Negative / boundary case: out-of-range catalog index leaves active flow unchanged.
        designer
            .flow_prototype
            .select_catalog_index(99)
            .expect("safe no-op");
        assert_eq!(designer.flow_prototype.flow.initial_screen, "menu_b");
    }
}
