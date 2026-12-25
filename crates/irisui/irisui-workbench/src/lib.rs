// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Iris Workbench (`irisui-workbench`)
//!
//! Desktop IDE and Professional Workbench Application Shell Framework for Iris UI.
//!
//! Provides high-level abstractions for building professional desktop creative software:
//! - Declarative application shell layouts (menubar, statusbar, dock tree, floating dialogs).
//! - Autonomous 3-branch lifecycle management (`Full Shell`, `Subtree Isolated Rebuild`, `In-place Dynamic Overlay`).
//! - Hardware-accelerated viewport and external texture hook integration points.
//! - Type-safe drag-and-drop payload management across panels and floating windows.
//! - Dual-layout synchronization eliminating visual jitter between retained node graphs and flexbox solvers.
//!
//! ## Design Guarantees
//!
//! - **100% Safe Rust**: Strictly forbids `unsafe` code (`#![forbid(unsafe_code)]`).
//! - **Engine Independence**: Strictly decoupled from game engine internals or ECS structures (`ae_core`, `hecs`).
//! - **Zero Frame Allocation**: Hot path runtime loops avoid dynamic heap reallocations.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod action_bus;
pub mod descriptors;
pub mod dialogs;
pub mod error;
pub mod hooks;
pub mod layout_sync;
pub mod lifecycle;
pub mod prelude;
pub mod secondary_windows;
pub mod workbench;

pub use action_bus::ActionBus;
pub use descriptors::{
    LiveRefreshInterval, MenuBarBrandingDescriptor, MenuBarDescriptor, MenuItemDescriptor,
    MenuRightItemDescriptor, MenuSectionDescriptor, PanelBackground, PanelBorder, PanelCatalog,
    PanelDrawFn, PanelMetadata, PanelRegistry, PanelRegistryTarget, PanelSurfaceStyle,
    RegistryActiveTabViewer, RegistryTabViewer, ScopedPanelContext, ScopedPanelDrawFn,
    ScopedPanelRegistry, ScopedWorkbenchPanel, StatefulPanel, StatefulPanelDrawFn,
    StatefulPanelLiveFn, StatusBarDescriptor, StatusPillDescriptor, StatusPillStyle,
    WorkbenchAppData, WorkbenchAppScope, WorkbenchDescriptor, WorkbenchPanel,
    WorkbenchPanelContext, WorkbenchPanelRegistry,
};
pub use dialogs::{
    ActiveDialog, ConfirmDialogDescriptor, ConfirmationDialogDescriptor, CustomDialogDescriptor,
    CustomModalRenderFn, CustomSheetRenderFn, DialogDescriptor, DialogFocusTrap, DialogHost,
    DialogKind, FloatingWindowDescriptor, InfoCardDialogDescriptor, InfoEntry,
    InputDialogDescriptor, ModalController, ModalDescriptor, ModalDismissReason, ModalOutcome,
    ModalStyle, ProgressModalDescriptor, PromptDialogDescriptor, SheetAnchor,
    SheetDialogDescriptor, WorkbenchModal,
};
pub use error::{WorkbenchError, WorkbenchResult};
pub use hooks::{
    AspectRatio, ClosureOverlayHook, ClosureVolatileHook, CustomOverlayHook, DragDropController,
    DragDropPayload, DragDropPreviewStyle, ExternalTextureView, OverlayAnchor, OverlayHook,
    OverlayHost, OverlayId, TypedDragDropPayload, VolatileCanvasHook, VolatileHookRegistry,
    VolatileRefreshResult, WorkbenchUiScopeExt,
};
pub use layout_sync::{
    DualLayoutEliminator, LayoutSyncMetrics, SubtreeEngines, synchronize_dock_frame,
    synchronize_dock_leaves,
};
pub use lifecycle::{
    EventInvalidationRoute, LifecycleBranch, LifecycleInputs, WorkbenchLifecycle,
    route_event_invalidation, route_event_invalidation_with_fallback,
};
pub use secondary_windows::{
    DOCK_FLOATING_WINDOW_ID_BASE, DetachedDockSync, SecondaryWindowAction, SecondaryWindowDispatch,
    SecondaryWindowFrameCtx, SecondaryWindowGpuHandles, SecondaryWindowManager,
    SecondaryWindowSurface, dock_floating_window_id, parse_dock_floating_window_id,
};
pub use workbench::{
    HoverTargetResolution, PointerState, UiDumpFilter, UiInspectionSummary, UiNodeDump, UiTreeDump,
    Workbench, WorkbenchChromeBuilderFn, WorkbenchExternalContext, WorkbenchFrameOutcome,
    WorkbenchFramePassResult, WorkbenchFrameRunner, WorkbenchFrameServices, WorkbenchFrameSync,
    WorkbenchFrameSyncParams, WorkbenchFrameUpdateParams, WorkbenchHost, WorkbenchHostEventResult,
    WorkbenchHostFrameParams, WorkbenchHostPass, WorkbenchOutcome, WorkbenchOwnedFrameParams,
    WorkbenchSurfaceFrameParams, WorkbenchSurfaceRender, resolve_hover_targets,
};
