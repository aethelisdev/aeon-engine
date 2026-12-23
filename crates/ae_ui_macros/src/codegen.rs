// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Safe token generation for `#[derive(UiWidget)]`, delegating property reads/writes to
//! `ae_ui_core::reflection::{get_prop_from_table, set_prop_in_table}`.

use crate::parse::{PropFieldType, PropSpec, WidgetSpec};
use proc_macro2::TokenStream;
use quote::{format_ident, quote};

/// Expands a validated [`WidgetSpec`] into `impl UiWidget` and an explicit
/// `register_ui_widget` registration helper.
pub(crate) fn expand_ui_widget(spec: &WidgetSpec) -> TokenStream {
    let ident = &spec.ident;
    let crate_path = &spec.crate_path;
    let (impl_generics, ty_generics, where_clause) = spec.generics.split_for_impl();
    let widget_name = &spec.widget_name;
    let schema_version = spec.schema_version;
    let role_ident = format_ident!("{}", spec.semantic_role);

    let descriptors = spec.props.iter().map(|p| expand_descriptor(crate_path, p));
    let accessors = spec
        .props
        .iter()
        .map(|p| expand_accessor(crate_path, ident, p));

    let label_expr = match &spec.label_field {
        Some(field) => quote! { ::std::string::ToString::to_string(&self.#field) },
        None => quote! { ::std::string::String::new() },
    };

    let register_helper = if spec.generics.params.is_empty() {
        quote! {
            impl #ident {
                /// Explicitly registers this widget type into `registry` with its declared schema version.
                pub fn register_ui_widget(registry: &mut #crate_path::reflection::UiWidgetRegistry) {
                    registry.register::<Self>(#schema_version);
                }

                fn __ae_ui_accessors() -> &'static [#crate_path::reflection::UiPropertyAccessor<Self>] {
                    static ACCESSORS: &[#crate_path::reflection::UiPropertyAccessor<#ident>] = &[
                        #(#accessors),*
                    ];
                    ACCESSORS
                }
            }
        }
    } else {
        quote! {}
    };

    quote! {
        impl #impl_generics #crate_path::contract::UiWidget for #ident #ty_generics #where_clause {
            fn static_type_name() -> &'static str
            where
                Self: Sized,
            {
                #widget_name
            }

            fn widget_type_name(&self) -> &'static str {
                #widget_name
            }

            fn semantics(&self, ctx: &#crate_path::contract::UiWidgetContext<'_>) -> #crate_path::contract::UiSemantics {
                #crate_path::contract::UiSemantics {
                    role: #crate_path::contract::UiSemanticRole::#role_ident,
                    label: #label_expr,
                    disabled: !ctx.interactable,
                    ..::core::default::Default::default()
                }
            }

            fn apply_style(&mut self, _resolved: &#crate_path::contract::UiResolvedWidgetStyle) {}

            fn list_descriptors() -> &'static [#crate_path::reflection::UiPropertyDescriptor]
            where
                Self: Sized,
            {
                static DESCRIPTORS: &[#crate_path::reflection::UiPropertyDescriptor] = &[
                    #(#descriptors),*
                ];
                DESCRIPTORS
            }

            fn list_props(&self) -> &'static [#crate_path::reflection::UiPropertyDescriptor] {
                <Self as #crate_path::contract::UiWidget>::list_descriptors()
            }

            fn get_prop(
                &self,
                name: &str,
            ) -> ::core::result::Result<
                #crate_path::reflection::UiPropertyValue,
                #crate_path::reflection::UiReflectionError,
            > {
                #crate_path::reflection::get_prop_from_table(
                    #widget_name,
                    self,
                    Self::__ae_ui_accessors(),
                    name,
                )
            }

            fn set_prop(
                &mut self,
                name: &str,
                value: #crate_path::reflection::UiPropertyValue,
            ) -> ::core::result::Result<
                #crate_path::reflection::UiPropWriteOutcome,
                #crate_path::reflection::UiReflectionError,
            > {
                #crate_path::reflection::set_prop_in_table(
                    #widget_name,
                    self,
                    <Self as #crate_path::contract::UiWidget>::list_descriptors(),
                    Self::__ae_ui_accessors(),
                    name,
                    value,
                )
            }
        }

        #register_helper
    }
}

fn expand_descriptor(crate_path: &syn::Path, prop: &PropSpec) -> TokenStream {
    let name = &prop.prop_name;
    let kind_ident = match prop.field_type {
        PropFieldType::Bool => format_ident!("Bool"),
        PropFieldType::I32 | PropFieldType::I64 => format_ident!("Int"),
        PropFieldType::F32 => format_ident!("Float"),
        PropFieldType::String => format_ident!("Text"),
        PropFieldType::ColorRgba => format_ident!("Color"),
        PropFieldType::Vec2 => format_ident!("Vec2"),
        PropFieldType::AssetGuid => format_ident!("AssetGuid"),
        PropFieldType::EntityGuid => format_ident!("EntityGuid"),
    };

    let mut expr = quote! {
        #crate_path::reflection::UiPropertyDescriptor::new(
            #name,
            #crate_path::reflection::UiPropertyKind::#kind_ident,
        )
    };
    if let Some(display) = &prop.display_name {
        expr = quote! { #expr.with_display_name(#display) };
    }
    if let Some(category) = &prop.category {
        expr = quote! { #expr.with_category(#category) };
    }
    if prop.read_only {
        expr = quote! { #expr.read_only() };
    }
    if let Some((min, max)) = prop.range {
        expr = quote! { #expr.with_range(#min, #max) };
    }
    if let Some(step) = prop.step {
        expr = quote! { #expr.with_step(#step) };
    }
    if prop.dirty_layout || prop.dirty_text {
        let layout = prop.dirty_layout;
        let reason = if prop.dirty_text {
            format_ident!("TextChanged")
        } else {
            format_ident!("TransformChanged")
        };
        expr = quote! {
            #expr.with_dirty(
                ::ae_plugin_api::UiDirtyFlags {
                    layout_dirty: #layout,
                    paint_dirty: true,
                    ..::ae_plugin_api::UiDirtyFlags::clean()
                },
                #crate_path::dirty::DirtyReason::#reason,
            )
        };
    }
    expr
}

fn expand_accessor(
    crate_path: &syn::Path,
    struct_ident: &syn::Ident,
    prop: &PropSpec,
) -> TokenStream {
    let field = &prop.ident;
    let name = &prop.prop_name;
    let (getter_body, setter_body) = match prop.field_type {
        PropFieldType::Bool => (
            quote! { #crate_path::reflection::UiPropertyValue::Bool(w.#field) },
            quote! { if let #crate_path::reflection::UiPropertyValue::Bool(v) = val { w.#field = *v; } },
        ),
        PropFieldType::I32 => (
            quote! { #crate_path::reflection::UiPropertyValue::Int(i64::from(w.#field)) },
            quote! { if let #crate_path::reflection::UiPropertyValue::Int(v) = val { w.#field = (*v).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32; } },
        ),
        PropFieldType::I64 => (
            quote! { #crate_path::reflection::UiPropertyValue::Int(w.#field) },
            quote! { if let #crate_path::reflection::UiPropertyValue::Int(v) = val { w.#field = *v; } },
        ),
        PropFieldType::F32 => (
            quote! { #crate_path::reflection::UiPropertyValue::Float(w.#field) },
            quote! { if let #crate_path::reflection::UiPropertyValue::Float(v) = val { w.#field = *v; } },
        ),
        PropFieldType::String => (
            quote! { #crate_path::reflection::UiPropertyValue::Text(w.#field.clone()) },
            quote! { if let #crate_path::reflection::UiPropertyValue::Text(v) = val { w.#field = v.clone(); } },
        ),
        PropFieldType::ColorRgba => (
            quote! { #crate_path::reflection::UiPropertyValue::Color(w.#field) },
            quote! { if let #crate_path::reflection::UiPropertyValue::Color(v) = val { w.#field = *v; } },
        ),
        PropFieldType::Vec2 => (
            quote! { #crate_path::reflection::UiPropertyValue::Vec2(w.#field) },
            quote! { if let #crate_path::reflection::UiPropertyValue::Vec2(v) = val { w.#field = *v; } },
        ),
        PropFieldType::AssetGuid => (
            quote! { #crate_path::reflection::UiPropertyValue::AssetGuid(w.#field) },
            quote! { if let #crate_path::reflection::UiPropertyValue::AssetGuid(v) = val { w.#field = *v; } },
        ),
        PropFieldType::EntityGuid => (
            quote! { #crate_path::reflection::UiPropertyValue::EntityGuid(w.#field) },
            quote! { if let #crate_path::reflection::UiPropertyValue::EntityGuid(v) = val { w.#field = *v; } },
        ),
    };
    quote! {
        #crate_path::reflection::UiPropertyAccessor {
            name: #name,
            getter: |w: &#struct_ident| #getter_body,
            setter: |w: &mut #struct_ident, val: &#crate_path::reflection::UiPropertyValue| { #setter_body },
        }
    }
}
