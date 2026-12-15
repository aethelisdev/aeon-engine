// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Declarative Workbench Descriptors
//!
//! Provides declarative configuration descriptors for application menu bars,
//! bottom status bars, telemetry pills, generic panel registries, autonomous panels,
//! and the composite application shell workbench descriptor.

pub mod menu;
pub mod panel;
pub mod panel_catalog;
pub mod panel_registry;
pub mod panel_surface;
pub mod scoped_registry;
pub mod stateful_panel;
pub mod status;
pub mod workbench;

#[cfg(test)]
mod tests;

pub use menu::{
    MenuBarBrandingDescriptor, MenuBarDescriptor, MenuItemDescriptor, MenuRightItemDescriptor,
    MenuSectionDescriptor,
};
pub use panel::{
    LiveRefreshInterval, PanelMetadata, ScopedPanelContext, ScopedWorkbenchPanel, WorkbenchAppData,
    WorkbenchAppScope, WorkbenchPanel, WorkbenchPanelContext,
};
pub use panel_catalog::{
    PanelCatalog, PanelRegistryTarget, RegistryActiveTabViewer, RegistryTabViewer,
};
pub use panel_registry::{PanelDrawFn, PanelRegistry, WorkbenchPanelRegistry};
pub use panel_surface::{PanelBackground, PanelBorder, PanelSurfaceStyle};
pub use scoped_registry::{ScopedPanelDrawFn, ScopedPanelRegistry};
pub use stateful_panel::{StatefulPanel, StatefulPanelDrawFn, StatefulPanelLiveFn};
pub use status::{StatusBarDescriptor, StatusPillDescriptor, StatusPillStyle};
pub use workbench::WorkbenchDescriptor;
