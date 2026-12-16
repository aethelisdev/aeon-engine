// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unified [`UiWidget`] trait contract binding accessibility semantics, resolved styling, and
//! property reflection into a single zero-`unsafe` abstraction.

use super::semantics::{UiSemantics, UiWidgetContext};
use super::style_resolved::UiResolvedWidgetStyle;
use crate::reflection::{
    UiPropWriteOutcome, UiPropertyDescriptor, UiPropertyValue, UiReflectionError,
};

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
