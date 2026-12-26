// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Launcher-specific composite card and button builders implemented cleanly atop `irisui` primitives.

pub mod action_card;
pub mod labeled_input;
pub mod nav_item;
pub mod primary_button;
pub mod selection_card;

pub use action_card::{ActionCardConfig, ActionCardExt, ActionCardSecondaryButton};
pub use labeled_input::{LabeledInputButton, LabeledInputConfig, LabeledInputExt};
pub use nav_item::{NavItemConfig, NavItemExt};
pub use primary_button::{PrimaryButtonConfig, PrimaryButtonExt};
pub use selection_card::{SelectionCardConfig, SelectionCardExt};
