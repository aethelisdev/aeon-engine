# `ae_ui_macros`

Zero-`unsafe` procedural derive macros (`#[derive(UiWidget)]`) for registering static Rust custom UI widgets with `ae-ui-core`'s `UiWidgetRegistry`.

## Crate Boundary
- **Owned**: `#[derive(UiWidget)]` attribute parsing (`#[ui_widget(...)]`, `#[ui_prop(...)]`) and safe code generation delegating directly to `ae_ui_core::reflection::{UiPropertyDescriptor, UiPropertyAccessor, get_prop_from_table, set_prop_in_table}`.
- **Allowed Dependencies**: `proc-macro2`, `quote`, `syn`.
- **Forbidden**: GPU (`wgpu`), runtime globals/inventory magic, `unsafe` code, FFI vtables, or editor dependencies. Registration into `UiWidgetRegistry` is always explicit (`YourWidget::register_ui_widget(&mut registry)`).
