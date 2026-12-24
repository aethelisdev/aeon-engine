// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Application-level `#[derive(UiWidget)]` sample component demonstrating static zero-`unsafe`
//! widget registration, property reflection, semantics, and schema-versioned state snapshots
//! inside [`UiRuntimeState::widget_registry`](super::UiRuntimeState).

use ae_ui::core::reflection::UiWidgetRegistry;
use ae_ui_macros::UiWidget;
use serde::{Deserialize, Serialize};

/// Reusable status badge component generated via `#[derive(UiWidget)]` and registered in
/// [`UiRuntimeState::new`](super::UiRuntimeState::new).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, UiWidget)]
#[ui_widget(
    name = "HudBadge",
    role = "Label",
    schema_version = 1,
    label_field = "label"
)]
pub struct HudBadgeWidget {
    /// Display caption rendered inside the badge capsule.
    #[ui_prop(display = "Label", category = "Content", text)]
    pub label: String,
    /// Numeric counter value displayed alongside the label.
    #[ui_prop(display = "Count", category = "Data", range(0.0, 99999.0), step = 1.0)]
    pub count: i32,
    /// Linear RGBA accent tint applied to the badge background.
    #[ui_prop(display = "Tint", category = "Appearance")]
    pub tint: [f32; 4],
    /// Whether the badge is visually highlighted.
    #[ui_prop(display = "Highlighted", category = "Appearance")]
    pub highlighted: bool,
}

impl Default for HudBadgeWidget {
    fn default() -> Self {
        Self {
            label: "Badge".to_string(),
            count: 0,
            tint: [0.22, 0.54, 0.92, 1.0],
            highlighted: false,
        }
    }
}

/// Registers built-in `#[derive(UiWidget)]` application widgets into `registry`.
pub fn register_app_widgets(registry: &mut UiWidgetRegistry) {
    registry.register_default::<HudBadgeWidget>(1);
}

/// Returns a shared [`std::sync::Arc<UiWidgetRegistry>`] containing all built-in atomic widgets
/// plus application `#[derive(UiWidget)]` widgets so simulation, `AccessKit`, live-push, and the
/// editor Inspector all share one authoritative registry SSOT.
pub fn app_ui_widget_registry() -> std::sync::Arc<UiWidgetRegistry> {
    static REGISTRY: std::sync::OnceLock<std::sync::Arc<UiWidgetRegistry>> =
        std::sync::OnceLock::new();
    std::sync::Arc::clone(REGISTRY.get_or_init(|| {
        let mut reg = UiWidgetRegistry::new();
        ae_ui::widgets::register_atomic_widgets(&mut reg);
        register_app_widgets(&mut reg);
        std::sync::Arc::new(reg)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_ecs::World;
    use ae_ui::core::reflection::{UiPropWriteOutcome, UiPropertyValue};

    #[test]
    fn test_hud_badge_derived_widget_registers_and_reflects_props() {
        let mut reg = UiWidgetRegistry::new();
        register_app_widgets(&mut reg);
        assert!(reg.contains("HudBadge"));

        let mut world = World::new();
        let ent = world.spawn((HudBadgeWidget::default(),));
        assert!(matches!(
            reg.set_prop(
                &mut world,
                ent,
                "HudBadge",
                "count",
                UiPropertyValue::Int(42),
            ),
            Ok(UiPropWriteOutcome::Changed { .. })
        ));
        assert_eq!(
            reg.get_prop(&world, ent, "HudBadge", "count").expect("get"),
            UiPropertyValue::Int(42)
        );
        // Negative case: out-of-range write is rejected safely.
        assert!(
            reg.set_prop(
                &mut world,
                ent,
                "HudBadge",
                "count",
                UiPropertyValue::Int(-5),
            )
            .is_err()
        );
    }
}
