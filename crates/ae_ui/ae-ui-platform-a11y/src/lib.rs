// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Isolated OS accessibility adapters connecting `accesskit::TreeUpdate` payloads to native
//! screen readers (`accesskit_winit`) and `UiLiveRegionQueue` announcements to OS speech (`tts`).

pub mod screen_reader;
pub mod speech;

pub use screen_reader::OsScreenReaderAdapter;
pub use speech::OsTtsBackend;
