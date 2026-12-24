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

        // Negative case: disconnected closed port surfaces error without panicking.
        let mut bad_transport = TcpLivePushTransport::new(addr);
        assert!(
            push_ui_state_to_transport(&mut bad_transport, &mut rev, &designer, &world).is_err()
        );
    }
}
