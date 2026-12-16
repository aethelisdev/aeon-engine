// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Parameterized reusable UI template assets (`.aeuitemplate`), multi-axis Variant Set matrices
//! (`Size x State`), and non-destructive `UiPrefabInstanceLink` override diff resolution.

pub mod diff;
pub mod schema;
pub mod variant;

#[cfg(test)]
mod tests;

pub use diff::{
    UiResolvedTemplateNode, UiResolvedTemplateState, UiTemplateApplyReport,
    apply_template_to_world, compute_property_override_diff, resolve_template_instance,
};
pub use schema::{
    UiExposedPropBindingTarget, UiExposedPropDef, UiTemplateAsset, UiTemplateNodeSnapshot,
};
pub use variant::{
    UiExposedPropValue, UiTemplateError, UiVariantAxis, UiVariantPatchOp, UiVariantRule,
    UiVariantSet,
};
