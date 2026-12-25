// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Wasmtime async-fiber guest memory staging helpers for [`HostUiQuery`] (`vm`/`prop`/`col`
//! path pre-validation and POD/UTF-8 write-back relocation).

use super::linker::{PreparedQuery, StagedWriteBack};
use crate::abi_contract::read_guest_bytes;
use crate::host_dispatch::{HostQueryResult, HostUiQuery, HostWorldQuery};

const MAX_UI_PATH_STAGE_BYTES: usize = 512;

fn immediate_err(query: HostUiQuery, res: HostQueryResult) -> PreparedQuery {
    PreparedQuery {
        relocated: HostWorldQuery::Ui(query),
        write_back: StagedWriteBack::None,
        immediate_error: Some(res),
    }
}

fn check_out_bounds(guest_mem: &[u8], out_ptr: i32, len: usize) -> bool {
    !guest_mem.is_empty()
        && usize::try_from(out_ptr)
            .ok()
            .and_then(|start| start.checked_add(len))
            .is_some_and(|end| end <= guest_mem.len())
}

fn stage_out_only(
    guest_mem: &[u8],
    staged_bytes: &mut Vec<u8>,
    out_ptr: i32,
    out_cap: i32,
    max_string_bytes: usize,
    build: impl FnOnce(i32, i32) -> HostUiQuery,
) -> PreparedQuery {
    let valid_cap = usize::try_from(out_cap)
        .ok()
        .filter(|&cap| check_out_bounds(guest_mem, out_ptr, cap));
    let Some(cap) = valid_cap else {
        return immediate_err(build(out_ptr, out_cap), HostQueryResult::I32(-2));
    };
    let capped = cap.min(max_string_bytes);
    staged_bytes.resize(capped, 0);
    PreparedQuery {
        relocated: HostWorldQuery::Ui(build(0, capped as i32)),
        write_back: StagedWriteBack::OnNonNegativeTruncated {
            dest_ptr: out_ptr,
            byte_cap: capped,
        },
        immediate_error: None,
    }
}

struct StagePathsPodSpec {
    in_a: (i32, i32),
    in_b: Option<(i32, i32)>,
    out_pod: Option<(i32, usize)>,
    max_path_bytes: usize,
}

fn stage_paths_with_pod_out(
    guest_mem: &[u8],
    staged_bytes: &mut Vec<u8>,
    orig: HostUiQuery,
    spec: StagePathsPodSpec,
    build: impl FnOnce((i32, i32), (i32, i32), i32) -> HostUiQuery,
) -> PreparedQuery {
    let out_len = if let Some((out_ptr, byte_len)) = spec.out_pod {
        if !check_out_bounds(guest_mem, out_ptr, byte_len) {
            return immediate_err(orig, HostQueryResult::I32(-2));
        }
        byte_len
    } else {
        0
    };
    let Ok(bytes_a) = read_guest_bytes(guest_mem, spec.in_a.0, spec.in_a.1, spec.max_path_bytes)
    else {
        return immediate_err(orig, HostQueryResult::I32(-2));
    };
    let bytes_b = if let Some((bp, bl)) = spec.in_b {
        let Ok(b) = read_guest_bytes(guest_mem, bp, bl, spec.max_path_bytes) else {
            return immediate_err(orig, HostQueryResult::I32(-2));
        };
        Some(b)
    } else {
        None
    };

    staged_bytes.resize(out_len, 0);
    let a_ptr = staged_bytes.len() as i32;
    staged_bytes.extend_from_slice(bytes_a);
    let b_span = if let Some(b) = bytes_b {
        let bp = staged_bytes.len() as i32;
        staged_bytes.extend_from_slice(b);
        (bp, b.len() as i32)
    } else {
        (0, 0)
    };
    let write_back = match spec.out_pod {
        Some((dest_ptr, byte_len)) => StagedWriteBack::OnSuccessOne { dest_ptr, byte_len },
        None => StagedWriteBack::None,
    };
    PreparedQuery {
        relocated: HostWorldQuery::Ui(build((a_ptr, bytes_a.len() as i32), b_span, 0)),
        write_back,
        immediate_error: None,
    }
}

struct StagePathsStrSpec {
    in_a: (i32, i32),
    in_b: Option<(i32, i32)>,
    out_buf: (i32, i32),
    max_path_bytes: usize,
    max_string_bytes: usize,
}

fn stage_paths_with_str_out(
    guest_mem: &[u8],
    staged_bytes: &mut Vec<u8>,
    orig: HostUiQuery,
    spec: StagePathsStrSpec,
    build: impl FnOnce((i32, i32), (i32, i32), i32, i32) -> HostUiQuery,
) -> PreparedQuery {
    let (out_ptr, out_cap) = spec.out_buf;
    let valid_cap = usize::try_from(out_cap)
        .ok()
        .filter(|&cap| check_out_bounds(guest_mem, out_ptr, cap));
    let Some(cap) = valid_cap else {
        return immediate_err(orig, HostQueryResult::I32(-2));
    };
    let Ok(bytes_a) = read_guest_bytes(guest_mem, spec.in_a.0, spec.in_a.1, spec.max_path_bytes)
    else {
        return immediate_err(orig, HostQueryResult::I32(-2));
    };
    let bytes_b = if let Some((bp, bl)) = spec.in_b {
        let Ok(b) = read_guest_bytes(guest_mem, bp, bl, spec.max_path_bytes) else {
            return immediate_err(orig, HostQueryResult::I32(-2));
        };
        Some(b)
    } else {
        None
    };

    let capped = cap.min(spec.max_string_bytes);
    staged_bytes.resize(capped, 0);
    let a_ptr = staged_bytes.len() as i32;
    staged_bytes.extend_from_slice(bytes_a);
    let b_span = if let Some(b) = bytes_b {
        let bp = staged_bytes.len() as i32;
        staged_bytes.extend_from_slice(b);
        (bp, b.len() as i32)
    } else {
        (0, 0)
    };
    PreparedQuery {
        relocated: HostWorldQuery::Ui(build(
            (a_ptr, bytes_a.len() as i32),
            b_span,
            0,
            capped as i32,
        )),
        write_back: StagedWriteBack::OnNonNegativeTruncated {
            dest_ptr: out_ptr,
            byte_cap: capped,
        },
        immediate_error: None,
    }
}

/// Relocates any guest memory pointers in `query` into `staged_bytes` for Wasmtime fibers.
pub(super) fn prepare_ui_query(
    query: HostUiQuery,
    guest_mem: &[u8],
    staged_bytes: &mut Vec<u8>,
    max_string_bytes: usize,
) -> PreparedQuery {
    let max_path = MAX_UI_PATH_STAGE_BYTES.min(max_string_bytes);
    match query {
        HostUiQuery::VmGetBool { .. }
        | HostUiQuery::VmGetInt { .. }
        | HostUiQuery::VmGetFloat { .. }
        | HostUiQuery::VmGetString { .. }
        | HostUiQuery::VmGetColor { .. }
        | HostUiQuery::VmCollectionLen { .. } => {
            prepare_ui_vm_query(query, guest_mem, staged_bytes, max_path, max_string_bytes)
        }
        _ => prepare_ui_scene_query(query, guest_mem, staged_bytes, max_path, max_string_bytes),
    }
}

fn prepare_ui_vm_query(
    query: HostUiQuery,
    guest_mem: &[u8],
    staged_bytes: &mut Vec<u8>,
    max_path: usize,
    max_string_bytes: usize,
) -> PreparedQuery {
    match query {
        HostUiQuery::VmGetBool { .. }
        | HostUiQuery::VmGetInt { .. }
        | HostUiQuery::VmGetFloat { .. } => {
            prepare_ui_vm_scalar_query(query, guest_mem, staged_bytes, max_path)
        }
        _ => prepare_ui_vm_ext_query(query, guest_mem, staged_bytes, max_path, max_string_bytes),
    }
}

fn prepare_ui_vm_scalar_query(
    query: HostUiQuery,
    guest_mem: &[u8],
    staged_bytes: &mut Vec<u8>,
    max_path: usize,
) -> PreparedQuery {
    match query {
        HostUiQuery::VmGetBool {
            vm_ptr,
            vm_len,
            prop_ptr,
            prop_len,
        } => stage_paths_with_pod_out(
            guest_mem,
            staged_bytes,
            query,
            StagePathsPodSpec {
                in_a: (vm_ptr, vm_len),
                in_b: Some((prop_ptr, prop_len)),
                out_pod: None,
                max_path_bytes: max_path,
            },
            |a, b, _| HostUiQuery::VmGetBool {
                vm_ptr: a.0,
                vm_len: a.1,
                prop_ptr: b.0,
                prop_len: b.1,
            },
        ),
        HostUiQuery::VmGetInt {
            vm_ptr,
            vm_len,
            prop_ptr,
            prop_len,
            out_ptr,
        } => stage_paths_with_pod_out(
            guest_mem,
            staged_bytes,
            query,
            StagePathsPodSpec {
                in_a: (vm_ptr, vm_len),
                in_b: Some((prop_ptr, prop_len)),
                out_pod: Some((out_ptr, 8)),
                max_path_bytes: max_path,
            },
            |a, b, o| HostUiQuery::VmGetInt {
                vm_ptr: a.0,
                vm_len: a.1,
                prop_ptr: b.0,
                prop_len: b.1,
                out_ptr: o,
            },
        ),
        HostUiQuery::VmGetFloat {
            vm_ptr,
            vm_len,
            prop_ptr,
            prop_len,
            out_ptr,
        } => stage_paths_with_pod_out(
            guest_mem,
            staged_bytes,
            query,
            StagePathsPodSpec {
                in_a: (vm_ptr, vm_len),
                in_b: Some((prop_ptr, prop_len)),
                out_pod: Some((out_ptr, 4)),
                max_path_bytes: max_path,
            },
            |a, b, o| HostUiQuery::VmGetFloat {
                vm_ptr: a.0,
                vm_len: a.1,
                prop_ptr: b.0,
                prop_len: b.1,
                out_ptr: o,
            },
        ),
        other => PreparedQuery {
            relocated: HostWorldQuery::Ui(other),
            write_back: StagedWriteBack::None,
            immediate_error: None,
        },
    }
}

fn prepare_ui_vm_ext_query(
    query: HostUiQuery,
    guest_mem: &[u8],
    staged_bytes: &mut Vec<u8>,
    max_path: usize,
    max_string_bytes: usize,
) -> PreparedQuery {
    match query {
        HostUiQuery::VmGetString {
            vm_ptr,
            vm_len,
            prop_ptr,
            prop_len,
            out_ptr,
            out_cap,
        } => stage_paths_with_str_out(
            guest_mem,
            staged_bytes,
            query,
            StagePathsStrSpec {
                in_a: (vm_ptr, vm_len),
                in_b: Some((prop_ptr, prop_len)),
                out_buf: (out_ptr, out_cap),
                max_path_bytes: max_path,
                max_string_bytes,
            },
            |a, b, o, c| HostUiQuery::VmGetString {
                vm_ptr: a.0,
                vm_len: a.1,
                prop_ptr: b.0,
                prop_len: b.1,
                out_ptr: o,
                out_cap: c,
            },
        ),
        HostUiQuery::VmGetColor {
            vm_ptr,
            vm_len,
            prop_ptr,
            prop_len,
            out_ptr,
        } => stage_paths_with_pod_out(
            guest_mem,
            staged_bytes,
            query,
            StagePathsPodSpec {
                in_a: (vm_ptr, vm_len),
                in_b: Some((prop_ptr, prop_len)),
                out_pod: Some((out_ptr, 16)),
                max_path_bytes: max_path,
            },
            |a, b, o| HostUiQuery::VmGetColor {
                vm_ptr: a.0,
                vm_len: a.1,
                prop_ptr: b.0,
                prop_len: b.1,
                out_ptr: o,
            },
        ),
        HostUiQuery::VmCollectionLen {
            vm_ptr,
            vm_len,
            col_ptr,
            col_len,
        } => stage_paths_with_pod_out(
            guest_mem,
            staged_bytes,
            query,
            StagePathsPodSpec {
                in_a: (vm_ptr, vm_len),
                in_b: Some((col_ptr, col_len)),
                out_pod: None,
                max_path_bytes: max_path,
            },
            |a, b, _| HostUiQuery::VmCollectionLen {
                vm_ptr: a.0,
                vm_len: a.1,
                col_ptr: b.0,
                col_len: b.1,
            },
        ),
        other => PreparedQuery {
            relocated: HostWorldQuery::Ui(other),
            write_back: StagedWriteBack::None,
            immediate_error: None,
        },
    }
}

fn prepare_ui_scene_query(
    query: HostUiQuery,
    guest_mem: &[u8],
    staged_bytes: &mut Vec<u8>,
    max_path: usize,
    max_string_bytes: usize,
) -> PreparedQuery {
    match query {
        HostUiQuery::WidgetGetBool { .. }
        | HostUiQuery::WidgetGetFloat { .. }
        | HostUiQuery::WidgetGetString { .. }
        | HostUiQuery::WidgetGetColor { .. } => {
            prepare_ui_widget_query(query, guest_mem, staged_bytes, max_path, max_string_bytes)
        }
        HostUiQuery::FlowTop { out_ptr, out_cap } => stage_out_only(
            guest_mem,
            staged_bytes,
            out_ptr,
            out_cap,
            max_string_bytes,
            |o, c| HostUiQuery::FlowTop {
                out_ptr: o,
                out_cap: c,
            },
        ),
        HostUiQuery::FlowIsOpen { ptr, len } => stage_paths_with_pod_out(
            guest_mem,
            staged_bytes,
            query,
            StagePathsPodSpec {
                in_a: (ptr, len),
                in_b: None,
                out_pod: None,
                max_path_bytes: max_path,
            },
            |a, _, _| HostUiQuery::FlowIsOpen { ptr: a.0, len: a.1 },
        ),
        HostUiQuery::ThemeGet { out_ptr, out_cap } => stage_out_only(
            guest_mem,
            staged_bytes,
            out_ptr,
            out_cap,
            max_string_bytes,
            |o, c| HostUiQuery::ThemeGet {
                out_ptr: o,
                out_cap: c,
            },
        ),
        HostUiQuery::LocaleGet { out_ptr, out_cap } => stage_out_only(
            guest_mem,
            staged_bytes,
            out_ptr,
            out_cap,
            max_string_bytes,
            |o, c| HostUiQuery::LocaleGet {
                out_ptr: o,
                out_cap: c,
            },
        ),
        HostUiQuery::FlowDepth | HostUiQuery::FocusGet { .. } => PreparedQuery {
            relocated: HostWorldQuery::Ui(query),
            write_back: StagedWriteBack::None,
            immediate_error: None,
        },
        other => PreparedQuery {
            relocated: HostWorldQuery::Ui(other),
            write_back: StagedWriteBack::None,
            immediate_error: None,
        },
    }
}

fn prepare_ui_widget_query(
    query: HostUiQuery,
    guest_mem: &[u8],
    staged_bytes: &mut Vec<u8>,
    max_path: usize,
    max_string_bytes: usize,
) -> PreparedQuery {
    match query {
        HostUiQuery::WidgetGetBool {
            entity_bits,
            prop_ptr,
            prop_len,
        } => stage_paths_with_pod_out(
            guest_mem,
            staged_bytes,
            query,
            StagePathsPodSpec {
                in_a: (prop_ptr, prop_len),
                in_b: None,
                out_pod: None,
                max_path_bytes: max_path,
            },
            |a, _, _| HostUiQuery::WidgetGetBool {
                entity_bits,
                prop_ptr: a.0,
                prop_len: a.1,
            },
        ),
        HostUiQuery::WidgetGetFloat {
            entity_bits,
            prop_ptr,
            prop_len,
            out_ptr,
        } => stage_paths_with_pod_out(
            guest_mem,
            staged_bytes,
            query,
            StagePathsPodSpec {
                in_a: (prop_ptr, prop_len),
                in_b: None,
                out_pod: Some((out_ptr, 4)),
                max_path_bytes: max_path,
            },
            |a, _, o| HostUiQuery::WidgetGetFloat {
                entity_bits,
                prop_ptr: a.0,
                prop_len: a.1,
                out_ptr: o,
            },
        ),
        HostUiQuery::WidgetGetString {
            entity_bits,
            prop_ptr,
            prop_len,
            out_ptr,
            out_cap,
        } => stage_paths_with_str_out(
            guest_mem,
            staged_bytes,
            query,
            StagePathsStrSpec {
                in_a: (prop_ptr, prop_len),
                in_b: None,
                out_buf: (out_ptr, out_cap),
                max_path_bytes: max_path,
                max_string_bytes,
            },
            |a, _, o, c| HostUiQuery::WidgetGetString {
                entity_bits,
                prop_ptr: a.0,
                prop_len: a.1,
                out_ptr: o,
                out_cap: c,
            },
        ),
        HostUiQuery::WidgetGetColor {
            entity_bits,
            prop_ptr,
            prop_len,
            out_ptr,
        } => stage_paths_with_pod_out(
            guest_mem,
            staged_bytes,
            query,
            StagePathsPodSpec {
                in_a: (prop_ptr, prop_len),
                in_b: None,
                out_pod: Some((out_ptr, 16)),
                max_path_bytes: max_path,
            },
            |a, _, o| HostUiQuery::WidgetGetColor {
                entity_bits,
                prop_ptr: a.0,
                prop_len: a.1,
                out_ptr: o,
            },
        ),
        other => PreparedQuery {
            relocated: HostWorldQuery::Ui(other),
            write_back: StagedWriteBack::None,
            immediate_error: None,
        },
    }
}
