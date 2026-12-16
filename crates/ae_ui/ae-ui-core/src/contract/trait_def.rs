// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unified [`UiWidget`] trait contract binding accessibility semantics, resolved styling, and
//! property reflection into a single zero-`unsafe` abstraction.

use super::semantics::{UiSemantics, UiWidgetContext};
use super::style_resolved::UiResolvedWidgetStyle;
use crate::reflection::{
    UiPropWriteOutcome, UiPropertyDescriptor, UiPropertyValue, UiReflectionError,
};
use ae_ecs::Component;

/// Unified contract implemented by built-in widgets (`U3.3a–d`) and `#[derive(UiWidget)]` (`U7.2`).
///
/// Serves MVVM data binding (`U2.1b`), style cascade application (`U2.2`), timeline keyframe
/// animation (`U2.3`), `AccessKit` accessibility projection (`U4.3`), and declarative Inspector
/// rendering (`U5.4`) through one canonical interface.
pub trait UiWidget {
    /// Canonical stable widget identifier string (e.g. `"UiButton"`, `"UiSlider"`).
    fn static_type_name() -> &'static str
    where
        Self: Sized;

    /// Returns the canonical type name for trait-object inspection.
    fn widget_type_name(&self) -> &'static str;

    /// Projects accessibility role, label, value, and interaction states under `ctx`.
    fn semantics(&self, ctx: &UiWidgetContext<'_>) -> UiSemantics;

    /// Applies resolved cascade style tokens to visual widget fields.
    fn apply_style(&mut self, resolved: &UiResolvedWidgetStyle);

    /// Static descriptor slice exported for [`UiWidgetRegistry`](crate::reflection::UiWidgetRegistry)
    /// schema inspection without requiring a live widget instance.
    fn list_descriptors() -> &'static [UiPropertyDescriptor]
    where
        Self: Sized;

    /// Lists all reflectable properties exposed by this widget type.
    fn list_props(&self) -> &'static [UiPropertyDescriptor];

    /// Reads the current value of reflected property `name`, returning [`UiReflectionError::UnknownProperty`]
    /// when `name` is unrecognized.
    fn get_prop(&self, name: &str) -> Result<UiPropertyValue, UiReflectionError>;

    /// Writes `value` to reflected property `name`, validating type, read-only status, finiteness,
    /// numeric range, and equality before mutating state.
    fn set_prop(
        &mut self,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError>;
}

/// Zero-sized stateless adapter binding a foreign ECS [`Component`] `W` into
/// [`UiWidgetRegistry`](crate::reflection::UiWidgetRegistry) without violating Rust orphan rules.
///
/// Automatically satisfied by any component implementing [`UiWidget`], enabling one unified
/// reflection/semantics/style vtable for both built-in `ae_plugin_api` components and custom SDK
/// widgets.
pub trait UiWidgetAdapter<W: Component> {
    /// Canonical stable widget identifier string (e.g. `"UiButton"`, `"UiSlider"`).
    fn static_type_name() -> &'static str;

    /// Projects accessibility role, label, value, and interaction states for `widget` under `ctx`.
    fn semantics(widget: &W, ctx: &UiWidgetContext<'_>) -> UiSemantics;

    /// Applies resolved cascade style tokens to `widget`.
    fn apply_style(widget: &mut W, resolved: &UiResolvedWidgetStyle);

    /// Static descriptor slice exported for schema inspection without live component instances.
    fn list_descriptors() -> &'static [UiPropertyDescriptor];

    /// Reads reflected property `name` from `widget`.
    fn get_prop(widget: &W, name: &str) -> Result<UiPropertyValue, UiReflectionError>;

    /// Validates and writes `value` into reflected property `name` on `widget`.
    fn set_prop(
        widget: &mut W,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError>;
}

impl<W> UiWidgetAdapter<W> for W
where
    W: UiWidget + Component,
{
    fn static_type_name() -> &'static str {
        <W as UiWidget>::static_type_name()
    }

    fn semantics(widget: &W, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        <W as UiWidget>::semantics(widget, ctx)
    }

    fn apply_style(widget: &mut W, resolved: &UiResolvedWidgetStyle) {
        <W as UiWidget>::apply_style(widget, resolved);
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        <W as UiWidget>::list_descriptors()
    }

    fn get_prop(widget: &W, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        <W as UiWidget>::get_prop(widget, name)
    }

    fn set_prop(
        widget: &mut W,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        <W as UiWidget>::set_prop(widget, name, value)
    }
}
