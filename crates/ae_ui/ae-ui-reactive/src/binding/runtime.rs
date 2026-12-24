// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Runtime MVVM binding engine ([`UiBindingEngine`]) executing `OneTime`, `OneWay`, `TwoWay`,
//! `OneWayToSource`, and `UiObservableCollection` <-> `UiVirtualListController` propagation with
//! equality guards and a `MAX_PROPAGATION_PASSES = 4` circuit breaker.

use super::converter::UiConverterChain;
use super::diagnostics::{
    BindingDiagnostic, BindingDiagnosticKind, BindingDiagnosticSeverity, MAX_PROPAGATION_PASSES,
};
use super::path::UiPropertyPath;
use super::viewmodel::{UiViewModel, UiViewModelWriteOutcome};
use ae_ecs::{Entity, World};
use ae_ui_core::dirty::UiDirtyTracker;
use ae_ui_core::reflection::{UiPropWriteOutcome, UiPropertyValue, UiWidgetRegistry};
use ae_ui_core::virtual_list::UiVirtualListController;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Data propagation direction for a [`UiBinding`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum UiBindingMode {
    /// Copies source to target once on initial evaluation, then detaches from updates.
    OneTime,
    /// Automatically updates target whenever the ViewModel source path changes.
    #[default]
    OneWay,
    /// Bidirectional synchronization between ViewModel and target widget with loop protection.
    TwoWay,
    /// Automatically writes widget changes back into the ViewModel without pushing forward.
    OneWayToSource,
}

/// Destination endpoint updated or observed by a [`UiBinding`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiBindingTarget {
    /// Reflected widget property on `entity` managed via [`UiWidgetRegistry`].
    WidgetProperty {
        /// Target ECS entity ID.
        entity: Entity,
        /// Registered `UiWidget::static_type_name()` identifier.
        widget_type: String,
        /// Target property key inside the widget descriptor table.
        property: String,
    },
    /// Automatic count/dirty synchronization from a `UiObservableCollection` into a
    /// [`UiVirtualListController`] component on `entity`.
    VirtualListCollection {
        /// Entity holding [`UiVirtualListController`].
        entity: Entity,
    },
}

/// Registered MVVM binding edge connecting one ViewModel path to one widget or virtual-list target.
#[derive(Debug, Clone, PartialEq)]
pub struct UiBinding {
    /// Engine-assigned unique binding identifier.
    pub id: u64,
    /// Target [`UiViewModel::name`] inside [`UiBindingEngine`].
    pub view_model: String,
    /// Validated property path inside `view_model`.
    pub source_path: UiPropertyPath,
    /// Synchronization mode (`OneTime`, `OneWay`, `TwoWay`, `OneWayToSource`).
    pub mode: UiBindingMode,
    /// Target ECS endpoint.
    pub target: UiBindingTarget,
    /// Optional ordered value converter chain (evaluated forward and in reverse when invertible).
    pub converters: UiConverterChain,
    /// Allows disabling a binding temporarily without removing it.
    pub enabled: bool,
    initial_synced: bool,
    one_time_resolved: bool,
    last_known_target_value: Option<UiPropertyValue>,
    last_synced_collection_rev: u64,
}

impl UiBinding {
    /// Constructs an enabled [`UiBinding`] with pass-through conversion.
    #[must_use]
    pub fn new(
        id: u64,
        view_model: impl Into<String>,
        source_path: UiPropertyPath,
        mode: UiBindingMode,
        target: UiBindingTarget,
    ) -> Self {
        Self {
            id,
            view_model: view_model.into(),
            source_path,
            mode,
            target,
            converters: UiConverterChain::empty(),
            enabled: true,
            initial_synced: false,
            one_time_resolved: false,
            last_known_target_value: None,
            last_synced_collection_rev: 0,
        }
    }

    /// Attaches a value converter pipeline to this binding.
    #[must_use]
    pub fn with_converters(mut self, converters: UiConverterChain) -> Self {
        self.converters = converters;
        self
    }
}

/// Telemetry summary returned by [`UiBindingEngine::evaluate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UiBindingStepReport {
    /// Number of propagation passes executed (`<= MAX_PROPAGATION_PASSES`).
    pub passes_executed: u32,
    /// Total target or source writes that actually modified values this step.
    pub changes_committed: usize,
    /// `true` when the `MAX_PROPAGATION_PASSES = 4` circuit breaker interrupted an oscillating loop.
    pub halted_by_cycle_breaker: bool,
}

/// Deterministic MVVM coordinator managing ViewModels, bindings, virtual-list collection syncs,
/// convergence passes, and diagnostic trace logs.
#[derive(Default)]
pub struct UiBindingEngine {
    view_models: BTreeMap<String, UiViewModel>,
    bindings: Vec<UiBinding>,
    next_binding_id: u64,
    diagnostics: Vec<BindingDiagnostic>,
}

impl UiBindingEngine {
    /// Creates an empty binding coordinator.
    #[must_use]
    pub fn new() -> Self {
        Self {
            view_models: BTreeMap::new(),
            bindings: Vec::new(),
            next_binding_id: 1,
            diagnostics: Vec::new(),
        }
    }

    /// Inserts or replaces a named [`UiViewModel`].
    pub fn register_view_model(&mut self, vm: UiViewModel) {
        self.view_models.insert(vm.name.clone(), vm);
    }

    /// Borrows all registered ViewModels keyed by name.
    #[must_use]
    pub const fn view_models(&self) -> &BTreeMap<String, UiViewModel> {
        &self.view_models
    }

    /// Mutably borrows an existing ViewModel or inserts a fresh empty [`UiViewModel`] for `name`.
    pub fn get_or_create_view_model_mut(&mut self, name: &str) -> &mut UiViewModel {
        self.view_models
            .entry(name.to_owned())
            .or_insert_with(|| UiViewModel::new(name))
    }

    /// Borrows a registered ViewModel by name.
    #[must_use]
    pub fn view_model(&self, name: &str) -> Option<&UiViewModel> {
        self.view_models.get(name)
    }

    /// Mutably borrows a registered ViewModel by name.
    pub fn view_model_mut(&mut self, name: &str) -> Option<&mut UiViewModel> {
        self.view_models.get_mut(name)
    }

    /// Adds a binding and returns its assigned unique ID.
    pub fn add_binding(
        &mut self,
        view_model: impl Into<String>,
        source_path: UiPropertyPath,
        mode: UiBindingMode,
        target: UiBindingTarget,
        converters: UiConverterChain,
    ) -> u64 {
        let id = self.next_binding_id;
        self.next_binding_id = self.next_binding_id.saturating_add(1);
        let binding =
            UiBinding::new(id, view_model, source_path, mode, target).with_converters(converters);
        self.bindings.push(binding);
        id
    }

    /// Removes a binding by ID, returning `true` when found and removed.
    pub fn remove_binding(&mut self, binding_id: u64) -> bool {
        let before = self.bindings.len();
        self.bindings.retain(|b| b.id != binding_id);
        self.bindings.len() != before
    }

    /// Borrows all registered binding rules.
    #[must_use]
    pub fn bindings(&self) -> &[UiBinding] {
        &self.bindings
    }

    /// Removes all registered binding rules while preserving registered ViewModels.
    pub fn clear_bindings(&mut self) {
        self.bindings.clear();
    }

    /// Updates whether the binding identified by `binding_id` participates in evaluation.
    pub fn set_binding_enabled(&mut self, binding_id: u64, enabled: bool) -> bool {
        if let Some(binding) = self.bindings.iter_mut().find(|b| b.id == binding_id) {
            binding.enabled = enabled;
            true
        } else {
            false
        }
    }

    /// Returns accumulated diagnostic warnings and errors.
    #[must_use]
    pub fn diagnostics(&self) -> &[BindingDiagnostic] {
        &self.diagnostics
    }

    /// Clears diagnostic messages (typically before running a new frame or test assertion).
    pub fn clear_diagnostics(&mut self) {
        self.diagnostics.clear();
    }

    /// Appends an external or cross-system diagnostic (such as action-graph cycle breaking) to the
    /// single authoritative diagnostic log.
    pub fn push_diagnostic(&mut self, diagnostic: BindingDiagnostic) {
        self.diagnostics.push(diagnostic);
    }

    /// Evaluates active bindings against `world` and `registry`, converging `TwoWay` cycles under
    /// equality guards and cutting any non-converging loop at [`MAX_PROPAGATION_PASSES`].
    pub fn evaluate(
        &mut self,
        world: &mut World,
        registry: &UiWidgetRegistry,
        mut dirty_tracker: Option<&mut UiDirtyTracker>,
    ) -> UiBindingStepReport {
        let mut report = UiBindingStepReport::default();

        for pass in 1..=MAX_PROPAGATION_PASSES {
            report.passes_executed = pass;

            let mut fwd = EvalStepContext {
                world,
                registry,
                dirty_tracker: dirty_tracker.as_deref_mut(),
                diagnostics: &mut self.diagnostics,
            };
            let forward_changes = run_forward_pass(&self.view_models, &mut self.bindings, &mut fwd);
            for vm in self.view_models.values_mut() {
                vm.clear_dirty();
            }

            let reverse_changes = run_reverse_pass(
                &mut self.view_models,
                &mut self.bindings,
                &mut self.diagnostics,
                world,
                registry,
            );
            report.changes_committed += forward_changes + reverse_changes;

            let still_dirty = self.view_models.values().any(UiViewModel::has_dirty);
            if !still_dirty {
                return report;
            }
            if pass == MAX_PROPAGATION_PASSES {
                for vm in self.view_models.values_mut() {
                    vm.clear_dirty();
                }
                report.halted_by_cycle_breaker = true;
                record_diagnostic(
                    &mut self.diagnostics,
                    0,
                    BindingDiagnosticSeverity::Warning,
                    BindingDiagnosticKind::MaxPropagationPassesExceeded {
                        passes: MAX_PROPAGATION_PASSES,
                    },
                    format!(
                        "MVVM binding propagation exceeded MAX_PROPAGATION_PASSES ({MAX_PROPAGATION_PASSES}) and was cut"
                    ),
                );
                return report;
            }
        }

        report
    }
}

struct EvalStepContext<'a> {
    world: &'a mut World,
    registry: &'a UiWidgetRegistry,
    dirty_tracker: Option<&'a mut UiDirtyTracker>,
    diagnostics: &'a mut Vec<BindingDiagnostic>,
}

fn run_forward_pass(
    view_models: &BTreeMap<String, UiViewModel>,
    bindings: &mut [UiBinding],
    ctx: &mut EvalStepContext<'_>,
) -> usize {
    let mut changes = 0usize;
    for binding in bindings {
        if !binding.enabled
            || matches!(binding.mode, UiBindingMode::OneWayToSource)
            || (matches!(binding.mode, UiBindingMode::OneTime) && binding.one_time_resolved)
        {
            continue;
        }
        let Some(vm) = view_models.get(&binding.view_model) else {
            record_diagnostic(
                ctx.diagnostics,
                binding.id,
                BindingDiagnosticSeverity::Error,
                BindingDiagnosticKind::MissingViewModel {
                    view_model: binding.view_model.clone(),
                },
                format!("missing ViewModel '{}'", binding.view_model),
            );
            continue;
        };
        if binding.initial_synced && !vm.is_root_dirty(binding.source_path.root_key()) {
            continue;
        }
        changes += dispatch_forward_target(vm, binding, ctx);
    }
    changes
}

fn dispatch_forward_target(
    vm: &UiViewModel,
    binding: &mut UiBinding,
    ctx: &mut EvalStepContext<'_>,
) -> usize {
    match &binding.target {
        UiBindingTarget::WidgetProperty {
            entity,
            widget_type,
            property,
        } => {
            let entity = *entity;
            let raw = match vm.resolve_path(&binding.source_path) {
                Ok(val) => val,
                Err(err) => {
                    record_diagnostic(
                        ctx.diagnostics,
                        binding.id,
                        BindingDiagnosticSeverity::Error,
                        BindingDiagnosticKind::MissingPath {
                            view_model: vm.name.clone(),
                            path: binding.source_path.as_str().to_string(),
                        },
                        err.to_string(),
                    );
                    return 0;
                }
            };
            let converted = match binding.converters.convert_forward(&raw) {
                Ok(val) => val,
                Err(err) => {
                    record_diagnostic(
                        ctx.diagnostics,
                        binding.id,
                        BindingDiagnosticSeverity::Error,
                        BindingDiagnosticKind::ConversionFailed {
                            detail: err.to_string(),
                        },
                        err.to_string(),
                    );
                    return 0;
                }
            };
            let outcome =
                ctx.registry
                    .set_prop(ctx.world, entity, widget_type, property, converted.clone());
            match outcome {
                Ok(UiPropWriteOutcome::Changed {
                    dirty_flags,
                    dirty_reason,
                }) => {
                    if let Some(tracker) = ctx.dirty_tracker.as_deref_mut() {
                        let _ = tracker.mark_dirty(ctx.world, entity, dirty_flags, dirty_reason);
                    }
                    binding.last_known_target_value = Some(converted);
                    binding.initial_synced = true;
                    if binding.mode == UiBindingMode::OneTime {
                        binding.one_time_resolved = true;
                    }
                    1
                }
                Ok(UiPropWriteOutcome::Unchanged) => {
                    binding.last_known_target_value = Some(converted);
                    binding.initial_synced = true;
                    if binding.mode == UiBindingMode::OneTime {
                        binding.one_time_resolved = true;
                    }
                    0
                }
                Err(err) => {
                    record_diagnostic(
                        ctx.diagnostics,
                        binding.id,
                        BindingDiagnosticSeverity::Error,
                        BindingDiagnosticKind::TargetWriteFailed {
                            entity,
                            widget_type: widget_type.clone(),
                            property: property.clone(),
                            detail: err.to_string(),
                        },
                        err.to_string(),
                    );
                    0
                }
            }
        }
        UiBindingTarget::VirtualListCollection { entity } => {
            let entity = *entity;
            let col = match vm.resolve_collection(&binding.source_path) {
                Ok(c) => c,
                Err(err) => {
                    record_diagnostic(
                        ctx.diagnostics,
                        binding.id,
                        BindingDiagnosticSeverity::Error,
                        BindingDiagnosticKind::CollectionBindingMismatch {
                            detail: err.to_string(),
                        },
                        err.to_string(),
                    );
                    return 0;
                }
            };
            let mut rev = binding.last_synced_collection_rev;
            let synced = ctx
                .world
                .mutate::<UiVirtualListController, _>(entity, |ctrl| {
                    col.sync_to_virtual_list(ctrl, &mut rev)
                })
                .unwrap_or(false);
            binding.last_synced_collection_rev = rev;
            binding.initial_synced = true;
            usize::from(synced)
        }
    }
}

fn run_reverse_pass(
    view_models: &mut BTreeMap<String, UiViewModel>,
    bindings: &mut [UiBinding],
    diagnostics: &mut Vec<BindingDiagnostic>,
    world: &World,
    registry: &UiWidgetRegistry,
) -> usize {
    let mut changes = 0usize;
    for binding in bindings {
        if !binding.enabled
            || !matches!(
                binding.mode,
                UiBindingMode::TwoWay | UiBindingMode::OneWayToSource
            )
        {
            continue;
        }
        let UiBindingTarget::WidgetProperty {
            entity,
            widget_type,
            property,
        } = &binding.target
        else {
            continue;
        };

        let live = match registry.get_prop(world, *entity, widget_type, property) {
            Ok(val) => val,
            Err(err) => {
                record_diagnostic(
                    diagnostics,
                    binding.id,
                    BindingDiagnosticSeverity::Error,
                    BindingDiagnosticKind::TargetReadFailed {
                        entity: *entity,
                        widget_type: widget_type.clone(),
                        property: property.clone(),
                        detail: err.to_string(),
                    },
                    err.to_string(),
                );
                continue;
            }
        };

        let changed_externally = binding
            .last_known_target_value
            .as_ref()
            .is_none_or(|prev| !prev.approx_eq(&live));
        if !changed_externally {
            continue;
        }

        let reversed = match binding.converters.convert_reverse(&live) {
            Ok(val) => val,
            Err(err) => {
                record_diagnostic(
                    diagnostics,
                    binding.id,
                    BindingDiagnosticSeverity::Error,
                    BindingDiagnosticKind::ConversionFailed {
                        detail: err.to_string(),
                    },
                    err.to_string(),
                );
                binding.last_known_target_value = Some(live);
                continue;
            }
        };
        binding.last_known_target_value = Some(live);

        let Some(vm) = view_models.get_mut(&binding.view_model) else {
            record_diagnostic(
                diagnostics,
                binding.id,
                BindingDiagnosticSeverity::Error,
                BindingDiagnosticKind::MissingViewModel {
                    view_model: binding.view_model.clone(),
                },
                "missing ViewModel on reverse binding write".to_string(),
            );
            continue;
        };

        match vm.write_path(&binding.source_path, reversed) {
            Ok(UiViewModelWriteOutcome::Changed) => {
                changes += 1;
            }
            Ok(UiViewModelWriteOutcome::Unchanged) => {}
            Err(err) => {
                record_diagnostic(
                    diagnostics,
                    binding.id,
                    BindingDiagnosticSeverity::Error,
                    BindingDiagnosticKind::MissingPath {
                        view_model: binding.view_model.clone(),
                        path: binding.source_path.as_str().to_string(),
                    },
                    err.to_string(),
                );
            }
        }
    }
    changes
}

fn record_diagnostic(
    diagnostics: &mut Vec<BindingDiagnostic>,
    binding_id: u64,
    severity: BindingDiagnosticSeverity,
    kind: BindingDiagnosticKind,
    message: String,
) {
    diagnostics.push(BindingDiagnostic {
        binding_id,
        severity,
        kind,
        message,
    });
}
