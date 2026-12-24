// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Non-blocking TCP/LAN `AETP` hot-reload receiver and payload applier for standalone runtimes.

mod apply;
mod receiver;

pub use apply::{LivePushApplyKind, LivePushApplyOutcome, apply_live_push_payload};
pub use receiver::{DEFAULT_LIVE_PUSH_PORT, TcpLivePushReceiver};
