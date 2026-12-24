// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Applies validated [`UiTemplatePatch`] operations onto an ECS [`World`] while tracking
//! logical node keys owned by each sandboxed WASM widget instance.

use ae_ecs::{Entity, World};
use ae_plugin_api::{Parent, UiButton, UiDirtyFlags, UiElement, UiImage, UiPanel, UiText};
use ae_ui::core::dirty::{DirtyReason, UiDirtyTracker};
use ae_ui::core::reflection::{UiPropWriteOutcome, UiWidgetRegistry};
use ae_ui::core::template_patch::{UiTemplatePatch, UiTemplatePatchOp};
use ae_ui::reactive::style::UiStyleRef;
use std::collections::BTreeMap;

/// Borrowed ECS and reflection context passed to template patch application routines.
pub struct WasmPatchContext<'a> {
    /// Target ECS world receiving spawned or updated UI widget entities.
    pub world: &'a mut World,
    /// Widget reflection registry used for `SetProp` mutations.
    pub widget_registry: &'a UiWidgetRegistry,
    /// Optional dirty tracker updated when nodes change geometry, text, or style.
    pub dirty_tracker: Option<&'a mut UiDirtyTracker>,
}

/// Logical key-to-entity map owned by a single live WASM widget instance.
#[derive(Debug, Default, Clone)]
pub struct WasmWidgetInstanceNodes {
    /// Stable root slot key matching [`UiTemplatePatch::root_key`].
    pub root_key: String,
    /// Mapping from widget-local string keys to spawned ECS entities.
    pub nodes: BTreeMap<String, Entity>,
}

impl WasmWidgetInstanceNodes {
    /// Creates a node map anchored at `root_key` and `root_entity`.
    #[must_use]
    pub fn with_root(root_key: impl Into<String>, root_entity: Entity) -> Self {
        let key = root_key.into();
        let mut nodes = BTreeMap::new();
        nodes.insert(key.clone(), root_entity);
        Self {
            root_key: key,
            nodes,
        }
    }

    /// Returns `true` when `entity` belongs to this widget instance.
    #[must_use]
    pub fn owns_entity(&self, entity: Entity) -> bool {
        self.nodes.values().any(|&e| e == entity)
    }

    /// Resolves `key` to a live entity inside `world`, dropping stale entries lazily.
    fn resolve_live(&mut self, world: &World, key: &str) -> Option<Entity> {
        let ent = *self.nodes.get(key)?;
        if world.contains(ent) {
            Some(ent)
        } else {
            self.nodes.remove(key);
            None
        }
    }
}

/// Applies every operation in `patch` onto `ctx.world`, updating `instance` node bindings and
/// marking mutated entities dirty.
///
/// Returns the number of operations that changed or spawned ECS state.
pub fn apply_template_patch_to_world(
    ctx: &mut WasmPatchContext<'_>,
    instance: &mut WasmWidgetInstanceNodes,
    patch: &UiTemplatePatch,
) -> Result<usize, String> {
    if instance.root_key.is_empty() {
        instance.root_key = patch.root_key.clone();
    }
    let mut applied = 0usize;
    for op in &patch.ops {
        if apply_single_op(ctx, instance, op)? {
            applied += 1;
        }
    }
    Ok(applied)
}

fn apply_single_op(
    ctx: &mut WasmPatchContext<'_>,
    instance: &mut WasmWidgetInstanceNodes,
    op: &UiTemplatePatchOp,
) -> Result<bool, String> {
    match op {
        UiTemplatePatchOp::SpawnPrimitive {
            parent_key,
            child_key,
            widget_type,
        } => apply_spawn_primitive(ctx, instance, parent_key, child_key, widget_type),
        UiTemplatePatchOp::ClearChildren { target_key } => {
            Ok(apply_clear_children(ctx, instance, target_key))
        }
        UiTemplatePatchOp::SetVisible {
            target_key,
            visible,
        } => apply_set_visible(ctx, instance, target_key, *visible),
        UiTemplatePatchOp::SetText { target_key, text } => {
            apply_set_text(ctx, instance, target_key, text)
        }
        UiTemplatePatchOp::AddClass {
            target_key,
            class_name,
        } => apply_class_change(ctx, instance, target_key, class_name, true),
        UiTemplatePatchOp::RemoveClass {
            target_key,
            class_name,
        } => apply_class_change(ctx, instance, target_key, class_name, false),
        UiTemplatePatchOp::SetProp {
            target_key,
            property,
            value,
        } => apply_set_prop(ctx, instance, target_key, property, value),
    }
}

fn apply_spawn_primitive(
    ctx: &mut WasmPatchContext<'_>,
    instance: &mut WasmWidgetInstanceNodes,
    parent_key: &str,
    child_key: &str,
    widget_type: &str,
) -> Result<bool, String> {
    if instance.resolve_live(ctx.world, child_key).is_some() {
        return Ok(false);
    }
    let Some(parent_ent) = instance.resolve_live(ctx.world, parent_key) else {
        return Err(format!(
            "SpawnPrimitive parent key '{parent_key}' is not bound to a live entity"
        ));
    };
    let entity = match widget_type {
        "UiPanel" => ctx.world.spawn((
            UiElement::default(),
            Parent(parent_ent),
            UiStyleRef::new("UiPanel"),
            UiPanel::default(),
        )),
        "UiText" => ctx.world.spawn((
            UiElement::default(),
            Parent(parent_ent),
            UiStyleRef::new("UiText"),
            UiText::default(),
        )),
        "UiButton" => ctx.world.spawn((
            UiElement::default(),
            Parent(parent_ent),
            UiStyleRef::new("UiButton"),
            UiButton::default(),
        )),
        "UiImage" => ctx.world.spawn((
            UiElement::default(),
            Parent(parent_ent),
            UiStyleRef::new("UiImage"),
            UiImage::default(),
        )),
        other => {
            return Err(format!("Unsupported WASM widget primitive '{other}'"));
        }
    };
    instance.nodes.insert(child_key.to_owned(), entity);
    mark_entity_dirty(
        ctx,
        entity,
        UiDirtyFlags {
            layout_dirty: true,
            paint_dirty: true,
            style_dirty: true,
            ..Default::default()
        },
        DirtyReason::InitialSpawn,
    );
    Ok(true)
}

fn apply_clear_children(
    ctx: &mut WasmPatchContext<'_>,
    instance: &mut WasmWidgetInstanceNodes,
    target_key: &str,
) -> bool {
    let Some(root_ent) = instance.resolve_live(ctx.world, target_key) else {
        return false;
    };
    let mut to_remove: Vec<Entity> = vec![];
    let mut frontier: Vec<Entity> = vec![root_ent];
    while let Some(parent) = frontier.pop() {
        for &cand in instance.nodes.values() {
            if cand != root_ent
                && !to_remove.contains(&cand)
                && ctx
                    .world
                    .get_copied::<Parent>(cand)
                    .is_ok_and(|p| p.0 == parent)
            {
                to_remove.push(cand);
                frontier.push(cand);
            }
        }
    }
    if to_remove.is_empty() {
        return false;
    }
    instance.nodes.retain(|_, ent| !to_remove.contains(ent));
    for ent in to_remove {
        let _ = ctx.world.despawn(ent);
    }
    mark_entity_dirty(
        ctx,
        root_ent,
        UiDirtyFlags {
            layout_dirty: true,
            paint_dirty: true,
            ..Default::default()
        },
        DirtyReason::HierarchyChanged,
    );
    true
}

fn apply_set_visible(
    ctx: &mut WasmPatchContext<'_>,
    instance: &mut WasmWidgetInstanceNodes,
    target_key: &str,
    visible: bool,
) -> Result<bool, String> {
    let Some(ent) = instance.resolve_live(ctx.world, target_key) else {
        return Err(format!("SetVisible target key '{target_key}' not found"));
    };
    let mut changed = false;
    ctx.world
        .mutate::<UiElement, _>(ent, |el| {
            if el.visible != visible {
                el.visible = visible;
                changed = true;
            }
        })
        .map_err(|_| format!("Entity for '{target_key}' lacks UiElement"))?;
    if changed {
        mark_entity_dirty(
            ctx,
            ent,
            UiDirtyFlags {
                layout_dirty: true,
                paint_dirty: true,
                ..Default::default()
            },
            DirtyReason::HierarchyChanged,
        );
    }
    Ok(changed)
}

fn apply_set_text(
    ctx: &mut WasmPatchContext<'_>,
    instance: &mut WasmWidgetInstanceNodes,
    target_key: &str,
    text: &str,
) -> Result<bool, String> {
    let Some(ent) = instance.resolve_live(ctx.world, target_key) else {
        return Err(format!("SetText target key '{target_key}' not found"));
    };
    let mut changed = false;
    let mut found_component = false;
    if ctx
        .world
        .mutate::<UiText, _>(ent, |t| {
            found_component = true;
            if t.text != text {
                t.text.clear();
                t.text.push_str(text);
                changed = true;
            }
        })
        .is_err()
    {
        let _ = ctx.world.mutate::<UiButton, _>(ent, |b| {
            found_component = true;
            if b.text != text {
                b.text.clear();
                b.text.push_str(text);
                changed = true;
            }
        });
    }
    if !found_component {
        return Err(format!(
            "SetText target key '{target_key}' lacks UiText or UiButton"
        ));
    }
    if changed {
        mark_entity_dirty(
            ctx,
            ent,
            UiDirtyFlags {
                layout_dirty: true,
                paint_dirty: true,
                semantics_dirty: true,
                ..Default::default()
            },
            DirtyReason::TextChanged,
        );
    }
    Ok(changed)
}

fn apply_class_change(
    ctx: &mut WasmPatchContext<'_>,
    instance: &mut WasmWidgetInstanceNodes,
    target_key: &str,
    class_name: &str,
    add: bool,
) -> Result<bool, String> {
    let Some(ent) = instance.resolve_live(ctx.world, target_key) else {
        return Err(format!("Class update target key '{target_key}' not found"));
    };
    let mut changed = false;
    let mutated = ctx.world.mutate::<UiStyleRef, _>(ent, |sr| {
        if add {
            if !sr.classes.iter().any(|c| c == class_name) {
                sr.classes.push(class_name.to_owned());
                changed = true;
            }
        } else {
            let before = sr.classes.len();
            sr.classes.retain(|c| c != class_name);
            changed = sr.classes.len() != before;
        }
    });
    if mutated.is_err() && add {
        let mut sr = UiStyleRef::new("UiElement");
        sr.classes.push(class_name.to_owned());
        let _ = ctx.world.insert_one(ent, sr);
        changed = true;
    }
    if changed {
        mark_entity_dirty(
            ctx,
            ent,
            UiDirtyFlags {
                style_dirty: true,
                paint_dirty: true,
                ..Default::default()
            },
            DirtyReason::StyleChanged,
        );
    }
    Ok(changed)
}

fn apply_set_prop(
    ctx: &mut WasmPatchContext<'_>,
    instance: &mut WasmWidgetInstanceNodes,
    target_key: &str,
    property: &str,
    value: &ae_ui::core::reflection::UiPropertyValue,
) -> Result<bool, String> {
    let Some(ent) = instance.resolve_live(ctx.world, target_key) else {
        return Err(format!("SetProp target key '{target_key}' not found"));
    };
    let widget_type = ctx
        .world
        .inspect::<UiStyleRef, _>(ent, |sr| sr.element_type.clone())
        .ok()
        .unwrap_or_else(|| "UiElement".to_owned());
    let outcome = ctx
        .widget_registry
        .set_prop(ctx.world, ent, &widget_type, property, value.clone())
        .or_else(|_| {
            ctx.widget_registry
                .set_prop(ctx.world, ent, "UiElement", property, value.clone())
        })
        .map_err(|err| format!("SetProp '{widget_type}.{property}' failed: {err}"))?;
    match outcome {
        UiPropWriteOutcome::Changed {
            dirty_flags,
            dirty_reason,
        } => {
            mark_entity_dirty(ctx, ent, dirty_flags, dirty_reason);
            Ok(true)
        }
        UiPropWriteOutcome::Unchanged => Ok(false),
    }
}

fn mark_entity_dirty(
    ctx: &mut WasmPatchContext<'_>,
    entity: Entity,
    flags: UiDirtyFlags,
    reason: DirtyReason,
) {
    if let Some(tracker) = ctx.dirty_tracker.as_deref_mut() {
        let _ = tracker.mark_dirty(ctx.world, entity, flags, reason);
    }
}
