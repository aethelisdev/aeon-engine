// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Re-exports the single-source-of-truth quota-bounded [`SessionStore`] and [`SessionValue`]
//! definitions owned by `ae_scripting::host_bridge::scene`.

pub use ae_scripting::{
    MAX_SESSION_KEY_LEN, MAX_SESSION_KEYS, MAX_SESSION_STORE_BYTES as MAX_SESSION_BYTES,
    MAX_SESSION_VALUE_BYTES, SessionStore, SessionValue,
};
