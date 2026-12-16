// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Observable ViewModel storage ([`UiViewModel`]) and indexed item collections
//! ([`UiObservableCollection`]) with equality-guarded writes and automatic
//! [`UiVirtualListController`](ae_ui_core::virtual_list::UiVirtualListController) synchronization.

use super::diagnostics::UiBindingError;
use super::path::{UiPathSegment, UiPropertyPath};
use ae_ui_core::reflection::UiPropertyValue;
use ae_ui_core::virtual_list::UiVirtualListController;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Outcome of writing into a [`UiViewModel`] field, enforcing the TwoWay equality guard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiViewModelWriteOutcome {
    /// Target already held an approximately equal value (`approx_eq`); dirty state was not raised.
    Unchanged,
    /// Value changed, revision incremented, and dirty tracking was notified.
    Changed,
}

/// Change notification emitted whenever a [`UiObservableCollection`] mutates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UiCollectionDelta {
    /// Whole collection cleared to empty.
    Cleared,
    /// One item inserted at `index`.
    Inserted {
        /// Inserted item offset.
        index: usize,
    },
    /// One item removed from `index`.
    Removed {
        /// Removed item offset.
        index: usize,
    },
    /// Existing item at `index` updated or replaced.
    Updated {
        /// Updated item offset.
        index: usize,
    },
    /// Entire collection replaced with `len` items.
    Reset {
        /// New item count.
        len: usize,
    },
}

/// Single row/entry stored inside a [`UiObservableCollection`], mapping field keys to values.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct UiObservableItem {
    /// Named fields bound by virtualized row slot widgets (e.g. `"title"`, `"count"`, `"icon"`).
    pub fields: BTreeMap<String, UiPropertyValue>,
}

impl UiObservableItem {
    /// Creates an empty collection item row.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Builder-style helper inserting one field into this row.
    #[must_use]
    pub fn with_field(mut self, key: impl Into<String>, value: UiPropertyValue) -> Self {
        self.fields.insert(key.into(), value);
        self
    }

    /// Looks up `key` inside this item row.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&UiPropertyValue> {
        self.fields.get(key)
    }

    /// Writes `key` inside this item row with equality-guard semantics.
    pub fn set(
        &mut self,
        key: impl Into<String>,
        value: UiPropertyValue,
    ) -> Result<UiViewModelWriteOutcome, UiBindingError> {
        let key_str = key.into();
        if !value.is_finite_valid() {
            return Err(UiBindingError::NonFiniteValue { path: key_str });
        }
        if let Some(existing) = self.fields.get(&key_str)
            && existing.approx_eq(&value)
        {
            return Ok(UiViewModelWriteOutcome::Unchanged);
        }
        self.fields.insert(key_str, value);
        Ok(UiViewModelWriteOutcome::Changed)
    }
}

/// Observable list of structured items synchronized deterministically to virtual list controllers.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct UiObservableCollection {
    items: Vec<UiObservableItem>,
    revision: u64,
    pending_deltas: Vec<UiCollectionDelta>,
}

impl UiObservableCollection {
    /// Creates an empty observable collection.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Constructs a collection pre-populated with `items` at revision `1`.
    #[must_use]
    pub fn from_items(items: Vec<UiObservableItem>) -> Self {
        let len = items.len();
        Self {
            items,
            revision: 1,
            pending_deltas: vec![UiCollectionDelta::Reset { len }],
        }
    }

    /// Returns current item count.
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Returns `true` when zero items exist.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Monotonically incremented mutation revision number.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Borrows all items as a slice.
    #[must_use]
    pub fn items(&self) -> &[UiObservableItem] {
        &self.items
    }

    /// Borrows item at `index`.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<&UiObservableItem> {
        self.items.get(index)
    }

    /// Appends `item` to the end of the collection and increments [`Self::revision`].
    pub fn push(&mut self, item: UiObservableItem) {
        let index = self.items.len();
        self.items.push(item);
        self.revision = self.revision.saturating_add(1);
        self.pending_deltas
            .push(UiCollectionDelta::Inserted { index });
    }

    /// Inserts `item` at `index` (clamped safely to `self.len()`).
    pub fn insert(&mut self, index: usize, item: UiObservableItem) {
        let pos = index.min(self.items.len());
        self.items.insert(pos, item);
        self.revision = self.revision.saturating_add(1);
        self.pending_deltas
            .push(UiCollectionDelta::Inserted { index: pos });
    }

    /// Removes and returns item at `index`, returning `None` cleanly if out of bounds.
    pub fn remove(&mut self, index: usize) -> Option<UiObservableItem> {
        if index >= self.items.len() {
            return None;
        }
        let removed = self.items.remove(index);
        self.revision = self.revision.saturating_add(1);
        self.pending_deltas
            .push(UiCollectionDelta::Removed { index });
        Some(removed)
    }

    /// Replaces item at `index`, returning `false` cleanly if out of bounds.
    pub fn replace(&mut self, index: usize, item: UiObservableItem) -> bool {
        let Some(slot) = self.items.get_mut(index) else {
            return false;
        };
        if *slot == item {
            return true;
        }
        *slot = item;
        self.revision = self.revision.saturating_add(1);
        self.pending_deltas
            .push(UiCollectionDelta::Updated { index });
        true
    }

    /// Removes all items when non-empty and bumps [`Self::revision`].
    pub fn clear(&mut self) {
        if self.items.is_empty() {
            return;
        }
        self.items.clear();
        self.revision = self.revision.saturating_add(1);
        self.pending_deltas.push(UiCollectionDelta::Cleared);
    }

    /// Returns recorded structural deltas since [`Self::clear_deltas`].
    #[must_use]
    pub fn pending_deltas(&self) -> &[UiCollectionDelta] {
        &self.pending_deltas
    }

    /// Drains pending collection deltas.
    pub fn take_deltas(&mut self) -> Vec<UiCollectionDelta> {
        std::mem::take(&mut self.pending_deltas)
    }

    /// Synchronizes item count into a [`UiVirtualListController`] only if `last_synced_revision`
    /// lags [`Self::revision`], returning `true` when updated.
    pub fn sync_to_virtual_list(
        &self,
        controller: &mut UiVirtualListController,
        last_synced_revision: &mut u64,
    ) -> bool {
        if *last_synced_revision == self.revision {
            return false;
        }
        controller.set_item_count(self.items.len());
        *last_synced_revision = self.revision;
        true
    }
}

/// Heterogeneous value node inside a [`UiViewModel`] tree (`Scalar`, `Collection`, or nested `Object`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum UiViewModelValue {
    /// Leaf scalar value (`Bool`, `Int`, `Float`, `Text`, `Color`, `Vec2`, `AssetGuid`, `EntityGuid`, `Enum`).
    Scalar(UiPropertyValue),
    /// Observable collection bound to list/table views.
    Collection(UiObservableCollection),
    /// Nested keyed map enabling dot-separated paths such as `"player.health"`.
    Object(BTreeMap<String, UiViewModelValue>),
}

impl From<UiPropertyValue> for UiViewModelValue {
    fn from(value: UiPropertyValue) -> Self {
        Self::Scalar(value)
    }
}

impl From<UiObservableCollection> for UiViewModelValue {
    fn from(value: UiObservableCollection) -> Self {
        Self::Collection(value)
    }
}

/// Authoritative named MVVM data context holding scalar values, nested objects, and observable
/// item collections with change-tracking dirty keys.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct UiViewModel {
    /// Unique ViewModel identifier referenced by [`UiBinding::view_model`](super::UiBinding::view_model).
    pub name: String,
    fields: BTreeMap<String, UiViewModelValue>,
    dirty_roots: BTreeSet<String>,
    revision: u64,
}

impl UiViewModel {
    /// Creates an empty named ViewModel.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            fields: BTreeMap::new(),
            dirty_roots: BTreeSet::new(),
            revision: 0,
        }
    }

    /// Returns total committed state mutations on this ViewModel.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Borrows all top-level ViewModel entries (`Scalar`, `Collection`, or nested `Object`).
    #[must_use]
    pub const fn fields(&self) -> &BTreeMap<String, UiViewModelValue> {
        &self.fields
    }

    /// Returns `true` if any top-level property or collection changed since [`Self::clear_dirty`].
    #[must_use]
    pub fn has_dirty(&self) -> bool {
        !self.dirty_roots.is_empty()
    }

    /// Returns `true` when `root_key` was mutated during the active propagation cycle.
    #[must_use]
    pub fn is_root_dirty(&self, root_key: &str) -> bool {
        self.dirty_roots.contains(root_key)
    }

    /// Clears all pending dirty root notifications after a converged binding pass.
    pub fn clear_dirty(&mut self) {
        self.dirty_roots.clear();
    }

    /// Inserts or updates a scalar top-level property using strict equality guarding and
    /// floating-point finiteness validation.
    pub fn set(
        &mut self,
        key: impl Into<String>,
        value: UiPropertyValue,
    ) -> Result<UiViewModelWriteOutcome, UiBindingError> {
        let key_str = key.into();
        if !value.is_finite_valid() {
            return Err(UiBindingError::NonFiniteValue { path: key_str });
        }
        if let Some(UiViewModelValue::Scalar(existing)) = self.fields.get(&key_str)
            && existing.approx_eq(&value)
        {
            return Ok(UiViewModelWriteOutcome::Unchanged);
        }
        self.dirty_roots.insert(key_str.clone());
        self.fields.insert(key_str, UiViewModelValue::Scalar(value));
        self.revision = self.revision.saturating_add(1);
        Ok(UiViewModelWriteOutcome::Changed)
    }

    /// Inserts or replaces an observable collection under `key` and marks `key` dirty.
    pub fn set_collection(&mut self, key: impl Into<String>, collection: UiObservableCollection) {
        let key_str = key.into();
        self.dirty_roots.insert(key_str.clone());
        self.fields
            .insert(key_str, UiViewModelValue::Collection(collection));
        self.revision = self.revision.saturating_add(1);
    }

    /// Inserts or merges a nested child object under `key` (`"player.health"` style paths).
    pub fn set_nested(
        &mut self,
        path: &UiPropertyPath,
        value: UiPropertyValue,
    ) -> Result<UiViewModelWriteOutcome, UiBindingError> {
        self.write_path(path, value)
    }

    /// Reads a scalar property from top-level `key`, if present and scalar.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&UiPropertyValue> {
        match self.fields.get(key)? {
            UiViewModelValue::Scalar(v) => Some(v),
            UiViewModelValue::Collection(_) | UiViewModelValue::Object(_) => None,
        }
    }

    /// Borrows an observable collection stored at top-level `key`.
    #[must_use]
    pub fn collection(&self, key: &str) -> Option<&UiObservableCollection> {
        match self.fields.get(key)? {
            UiViewModelValue::Collection(col) => Some(col),
            UiViewModelValue::Scalar(_) | UiViewModelValue::Object(_) => None,
        }
    }

    /// Executes `f` on the [`UiObservableCollection`] stored under `key` and automatically marks
    /// `key` dirty if the collection revision advances.
    pub fn mutate_collection<R>(
        &mut self,
        key: &str,
        f: impl FnOnce(&mut UiObservableCollection) -> R,
    ) -> Option<R> {
        let Some(UiViewModelValue::Collection(col)) = self.fields.get_mut(key) else {
            return None;
        };
        let before = col.revision();
        let res = f(col);
        if col.revision() != before {
            self.dirty_roots.insert(key.to_string());
            self.revision = self.revision.saturating_add(1);
        }
        Some(res)
    }

    /// Resolves a structured [`UiPropertyPath`] (supporting nested objects, `"collection.count"`,
    /// and `"collection[index].field"`) into a [`UiPropertyValue`].
    pub fn resolve_path(&self, path: &UiPropertyPath) -> Result<UiPropertyValue, UiBindingError> {
        resolve_segments_in_map(&self.fields, path.segments(), path.as_str())
    }

    /// Resolves an observable collection at `path` (supports top-level or nested object collections).
    pub fn resolve_collection(
        &self,
        path: &UiPropertyPath,
    ) -> Result<&UiObservableCollection, UiBindingError> {
        let mut map = &self.fields;
        let segments = path.segments();
        for (idx, seg) in segments.iter().enumerate() {
            let is_last = idx + 1 == segments.len();
            match seg {
                UiPathSegment::Field(name) => {
                    let Some(entry) = map.get(name) else {
                        return Err(UiBindingError::UnresolvedPath {
                            path: path.as_str().to_string(),
                            detail: format!("missing field '{name}'"),
                        });
                    };
                    if is_last {
                        let UiViewModelValue::Collection(col) = entry else {
                            return Err(UiBindingError::UnresolvedPath {
                                path: path.as_str().to_string(),
                                detail: format!("field '{name}' is not an observable collection"),
                            });
                        };
                        return Ok(col);
                    }
                    let UiViewModelValue::Object(child) = entry else {
                        return Err(UiBindingError::UnresolvedPath {
                            path: path.as_str().to_string(),
                            detail: format!("segment '{name}' is not a nested object"),
                        });
                    };
                    map = child;
                }
                UiPathSegment::IndexedField { field, .. } => {
                    return Err(UiBindingError::UnresolvedPath {
                        path: path.as_str().to_string(),
                        detail: format!("indexed segment '{field}[...]' cannot name a collection"),
                    });
                }
            }
        }
        Err(UiBindingError::UnresolvedPath {
            path: path.as_str().to_string(),
            detail: "empty path".to_string(),
        })
    }

    /// Writes `value` along a [`UiPropertyPath`], auto-creating intermediate object maps when missing
    /// and enforcing strict equality guarding (`approx_eq`) and float finiteness.
    pub fn write_path(
        &mut self,
        path: &UiPropertyPath,
        value: UiPropertyValue,
    ) -> Result<UiViewModelWriteOutcome, UiBindingError> {
        if !value.is_finite_valid() {
            return Err(UiBindingError::NonFiniteValue {
                path: path.as_str().to_string(),
            });
        }
        let segments = path.segments();
        let outcome = write_segments_in_map(&mut self.fields, segments, value, path.as_str())?;
        if outcome == UiViewModelWriteOutcome::Changed {
            self.dirty_roots.insert(path.root_key().to_string());
            self.revision = self.revision.saturating_add(1);
        }
        Ok(outcome)
    }
}

fn resolve_segments_in_map(
    map: &BTreeMap<String, UiViewModelValue>,
    segments: &[UiPathSegment],
    full_path: &str,
) -> Result<UiPropertyValue, UiBindingError> {
    let mut current_map = map;
    for (idx, seg) in segments.iter().enumerate() {
        let is_last = idx + 1 == segments.len();
        match seg {
            UiPathSegment::Field(name) => {
                let Some(entry) = current_map.get(name) else {
                    return Err(UiBindingError::UnresolvedPath {
                        path: full_path.to_string(),
                        detail: format!("missing field '{name}'"),
                    });
                };
                match entry {
                    UiViewModelValue::Scalar(val) if is_last => return Ok(val.clone()),
                    UiViewModelValue::Object(child) if !is_last => current_map = child,
                    UiViewModelValue::Collection(col) if idx + 2 == segments.len() => {
                        if let UiPathSegment::Field(prop) = &segments[idx + 1]
                            && prop == "count"
                        {
                            return Ok(UiPropertyValue::Int(
                                i64::try_from(col.len()).unwrap_or(i64::MAX),
                            ));
                        }
                        return Err(UiBindingError::UnresolvedPath {
                            path: full_path.to_string(),
                            detail: "collection property supports '.count' or '[index].field'"
                                .to_string(),
                        });
                    }
                    _ => {
                        return Err(UiBindingError::UnresolvedPath {
                            path: full_path.to_string(),
                            detail: format!("unexpected value type at segment '{name}'"),
                        });
                    }
                }
            }
            UiPathSegment::IndexedField { field, index } => {
                let Some(UiViewModelValue::Collection(col)) = current_map.get(field) else {
                    return Err(UiBindingError::UnresolvedPath {
                        path: full_path.to_string(),
                        detail: format!("missing collection '{field}'"),
                    });
                };
                let Some(item) = col.get(*index) else {
                    return Err(UiBindingError::UnresolvedPath {
                        path: full_path.to_string(),
                        detail: format!("index {index} out of bounds (len {})", col.len()),
                    });
                };
                let Some(UiPathSegment::Field(item_field)) = segments.get(idx + 1) else {
                    return Err(UiBindingError::UnresolvedPath {
                        path: full_path.to_string(),
                        detail: "collection index must be followed by an item field name"
                            .to_string(),
                    });
                };
                if idx + 2 != segments.len() {
                    return Err(UiBindingError::UnresolvedPath {
                        path: full_path.to_string(),
                        detail: "nested indexing past collection item fields is unsupported"
                            .to_string(),
                    });
                }
                return item.get(item_field).cloned().ok_or_else(|| {
                    UiBindingError::UnresolvedPath {
                        path: full_path.to_string(),
                        detail: format!("missing item field '{item_field}' at index {index}"),
                    }
                });
            }
        }
    }
    Err(UiBindingError::UnresolvedPath {
        path: full_path.to_string(),
        detail: "empty path".to_string(),
    })
}

fn write_segments_in_map(
    map: &mut BTreeMap<String, UiViewModelValue>,
    segments: &[UiPathSegment],
    value: UiPropertyValue,
    full_path: &str,
) -> Result<UiViewModelWriteOutcome, UiBindingError> {
    let Some((first, rest)) = segments.split_first() else {
        return Err(UiBindingError::UnresolvedPath {
            path: full_path.to_string(),
            detail: "empty path".to_string(),
        });
    };
    match first {
        UiPathSegment::Field(name) => {
            if rest.is_empty() {
                if let Some(UiViewModelValue::Scalar(existing)) = map.get(name)
                    && existing.approx_eq(&value)
                {
                    return Ok(UiViewModelWriteOutcome::Unchanged);
                }
                if let Some(existing) = map.get(name)
                    && !matches!(existing, UiViewModelValue::Scalar(_))
                {
                    return Err(UiBindingError::UnresolvedPath {
                        path: full_path.to_string(),
                        detail: format!("cannot overwrite non-scalar entry '{name}' with scalar"),
                    });
                }
                map.insert(name.clone(), UiViewModelValue::Scalar(value));
                return Ok(UiViewModelWriteOutcome::Changed);
            }
            let entry = map
                .entry(name.clone())
                .or_insert_with(|| UiViewModelValue::Object(BTreeMap::new()));
            let UiViewModelValue::Object(child_map) = entry else {
                return Err(UiBindingError::UnresolvedPath {
                    path: full_path.to_string(),
                    detail: format!("segment '{name}' is not a nested object"),
                });
            };
            write_segments_in_map(child_map, rest, value, full_path)
        }
        UiPathSegment::IndexedField { field, index } => {
            if rest.len() != 1 {
                return Err(UiBindingError::UnresolvedPath {
                    path: full_path.to_string(),
                    detail: "indexed write requires exact '[index].field' target".to_string(),
                });
            }
            let UiPathSegment::Field(item_field) = &rest[0] else {
                return Err(UiBindingError::UnresolvedPath {
                    path: full_path.to_string(),
                    detail: "indexed write requires field name after '[index]'".to_string(),
                });
            };
            let Some(UiViewModelValue::Collection(col)) = map.get_mut(field) else {
                return Err(UiBindingError::UnresolvedPath {
                    path: full_path.to_string(),
                    detail: format!("missing collection '{field}'"),
                });
            };
            let Some(item) = col.items.get_mut(*index) else {
                return Err(UiBindingError::UnresolvedPath {
                    path: full_path.to_string(),
                    detail: format!("index {index} out of bounds"),
                });
            };
            let outcome = item.set(item_field.clone(), value)?;
            if outcome == UiViewModelWriteOutcome::Changed {
                col.revision = col.revision.saturating_add(1);
                col.pending_deltas
                    .push(UiCollectionDelta::Updated { index: *index });
            }
            Ok(outcome)
        }
    }
}
