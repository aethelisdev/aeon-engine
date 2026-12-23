// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Attribute parsing and type validation for `#[derive(UiWidget)]`.
//!
//! Rejects enums, tuple/unit structs, unknown attribute keys, and unsupported field types
//! with precise [`syn::Error`] spans at compile time.

use syn::parse::ParseStream;
use syn::{
    Data, DeriveInput, Error, Fields, Ident, LitFloat, LitInt, LitStr, Path, Result, Token, Type,
    parenthesized,
};

/// Supported reflected field value types mapped deterministically onto `UiPropertyKind`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PropFieldType {
    Bool,
    I32,
    I64,
    F32,
    String,
    ColorRgba,
    Vec2,
    AssetGuid,
    EntityGuid,
}

/// Struct-level configuration extracted from `#[ui_widget(...)]`.
pub(crate) struct WidgetSpec {
    pub(crate) ident: Ident,
    pub(crate) generics: syn::Generics,
    pub(crate) widget_name: String,
    pub(crate) semantic_role: String,
    pub(crate) schema_version: u32,
    pub(crate) label_field: Option<Ident>,
    pub(crate) crate_path: Path,
    pub(crate) props: Vec<PropSpec>,
}

/// Field-level metadata extracted from `#[ui_prop(...)]`.
pub(crate) struct PropSpec {
    pub(crate) ident: Ident,
    pub(crate) prop_name: String,
    pub(crate) field_type: PropFieldType,
    pub(crate) display_name: Option<String>,
    pub(crate) category: Option<String>,
    pub(crate) read_only: bool,
    pub(crate) range: Option<(f64, f64)>,
    pub(crate) step: Option<f64>,
    pub(crate) dirty_layout: bool,
    pub(crate) dirty_text: bool,
}

/// Parses and validates a [`DeriveInput`] into a [`WidgetSpec`].
pub(crate) fn parse_widget_spec(input: &DeriveInput) -> Result<WidgetSpec> {
    let Data::Struct(data_struct) = &input.data else {
        return Err(Error::new_spanned(
            &input.ident,
            "#[derive(UiWidget)] only supports structs with named fields",
        ));
    };
    let Fields::Named(named) = &data_struct.fields else {
        return Err(Error::new_spanned(
            &input.ident,
            "#[derive(UiWidget)] requires named struct fields",
        ));
    };

    if !input.generics.params.is_empty() {
        return Err(Error::new_spanned(
            &input.generics,
            "#[derive(UiWidget)] only supports non-generic structs",
        ));
    }

    let mut widget_name = input.ident.to_string();
    let mut semantic_role = "Container".to_string();
    let mut schema_version = 1_u32;
    let mut label_field_name: Option<String> = None;
    let mut crate_path: Path = syn::parse_str("::ae_ui_core")?;

    for attr in &input.attrs {
        if !attr.path().is_ident("ui_widget") {
            continue;
        }
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("name") {
                widget_name = meta.value()?.parse::<LitStr>()?.value();
                return Ok(());
            }
            if meta.path.is_ident("role") {
                semantic_role = meta.value()?.parse::<LitStr>()?.value();
                return Ok(());
            }
            if meta.path.is_ident("schema_version") {
                let lit = meta.value()?.parse::<LitInt>()?;
                let parsed = lit.base10_parse::<u32>()?;
                if parsed == 0 {
                    return Err(Error::new(lit.span(), "schema_version must be >= 1"));
                }
                schema_version = parsed;
                return Ok(());
            }
            if meta.path.is_ident("label_field") {
                label_field_name = Some(meta.value()?.parse::<LitStr>()?.value());
                return Ok(());
            }
            if meta.path.is_ident("crate_path") {
                let lit = meta.value()?.parse::<LitStr>()?;
                crate_path = syn::parse_str(&lit.value())?;
                return Ok(());
            }
            Err(meta.error("unknown #[ui_widget(...)] attribute key"))
        })?;
    }

    let mut props = Vec::new();
    let mut label_field: Option<Ident> = None;
    for field in &named.named {
        let Some(field_ident) = field.ident.clone() else {
            continue;
        };
        if label_field_name.as_deref() == Some(field_ident.to_string().as_str()) {
            label_field = Some(field_ident.clone());
        }
        let prop_attr = field.attrs.iter().find(|a| a.path().is_ident("ui_prop"));
        if let Some(attr) = prop_attr {
            let field_type = classify_field_type(&field.ty)?;
            props.push(parse_prop_attr(attr, field_ident, field_type)?);
        }
    }

    if let Some(expected_label) = label_field_name
        && label_field.is_none()
    {
        return Err(Error::new_spanned(
            &input.ident,
            format!("label_field '{expected_label}' does not match any field on this struct"),
        ));
    }

    Ok(WidgetSpec {
        ident: input.ident.clone(),
        generics: input.generics.clone(),
        widget_name,
        semantic_role,
        schema_version,
        label_field,
        crate_path,
        props,
    })
}

fn parse_prop_attr(
    attr: &syn::Attribute,
    ident: Ident,
    field_type: PropFieldType,
) -> Result<PropSpec> {
    let mut prop_name = ident.to_string();
    let mut display_name = None;
    let mut category = None;
    let mut read_only = false;
    let mut range = None;
    let mut step = None;
    let mut dirty_layout = false;
    let mut dirty_text = false;

    if matches!(attr.meta, syn::Meta::List(_)) {
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("name") {
                prop_name = meta.value()?.parse::<LitStr>()?.value();
                return Ok(());
            }
            if meta.path.is_ident("display") {
                display_name = Some(meta.value()?.parse::<LitStr>()?.value());
                return Ok(());
            }
            if meta.path.is_ident("category") {
                category = Some(meta.value()?.parse::<LitStr>()?.value());
                return Ok(());
            }
            if meta.path.is_ident("read_only") {
                read_only = true;
                return Ok(());
            }
            if meta.path.is_ident("layout") {
                dirty_layout = true;
                return Ok(());
            }
            if meta.path.is_ident("text") {
                dirty_text = true;
                return Ok(());
            }
            if meta.path.is_ident("step") {
                step = Some(parse_number_expr(meta.value()?)?);
                return Ok(());
            }
            if meta.path.is_ident("range") {
                let content;
                parenthesized!(content in meta.input);
                let min = parse_number_expr(&content)?;
                let _ = content.parse::<Token![,]>()?;
                let max = parse_number_expr(&content)?;
                range = Some((min, max));
                return Ok(());
            }
            Err(meta.error("unknown #[ui_prop(...)] attribute key"))
        })?;
    }

    Ok(PropSpec {
        ident,
        prop_name,
        field_type,
        display_name,
        category,
        read_only,
        range,
        step,
        dirty_layout,
        dirty_text,
    })
}

fn parse_number_expr(input: ParseStream<'_>) -> Result<f64> {
    let neg = input.parse::<Option<Token![-]>>()?.is_some();
    let val = if input.peek(LitFloat) {
        input.parse::<LitFloat>()?.base10_parse::<f64>()?
    } else if input.peek(LitInt) {
        input.parse::<LitInt>()?.base10_parse::<f64>()?
    } else {
        return Err(input.error("expected numeric literal"));
    };
    Ok(if neg { -val } else { val })
}

fn classify_field_type(ty: &Type) -> Result<PropFieldType> {
    if let Type::Array(arr) = ty {
        let is_f32 = matches!(
            arr.elem.as_ref(),
            Type::Path(p) if p.path.is_ident("f32")
        );
        if is_f32
            && let syn::Expr::Lit(len_lit) = &arr.len
            && let syn::Lit::Int(int_lit) = &len_lit.lit
        {
            return match int_lit.base10_parse::<usize>()? {
                2 => Ok(PropFieldType::Vec2),
                4 => Ok(PropFieldType::ColorRgba),
                _ => Err(Error::new_spanned(
                    ty,
                    "unsupported #[ui_prop] array length (expected [f32; 2] or [f32; 4])",
                )),
            };
        }
    }
    if let Type::Path(path) = ty
        && let Some(seg) = path.path.segments.last()
    {
        return match seg.ident.to_string().as_str() {
            "bool" => Ok(PropFieldType::Bool),
            "i32" => Ok(PropFieldType::I32),
            "i64" => Ok(PropFieldType::I64),
            "f32" => Ok(PropFieldType::F32),
            "String" => Ok(PropFieldType::String),
            "AssetGuid" => Ok(PropFieldType::AssetGuid),
            "EntityGuid" => Ok(PropFieldType::EntityGuid),
            other => Err(Error::new_spanned(
                ty,
                format!("unsupported #[ui_prop] field type '{other}'"),
            )),
        };
    }
    Err(Error::new_spanned(ty, "unsupported #[ui_prop] field type"))
}
