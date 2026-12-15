// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Controller and override compilation pipeline entry points.

mod machines;
mod tables;

pub use machines::{compile_controller, compile_override};
