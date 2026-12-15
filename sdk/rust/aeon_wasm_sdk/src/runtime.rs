// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Compact `#![no_std]` WebAssembly guest heap allocator and panic-to-trap handler.
//!
//! Enables `alloc::vec::Vec` and `alloc::string::String` inside `#![no_std]` guest crates
//! without pulling external allocator crates or exhausting linear memory over long sessions.

use core::alloc::{GlobalAlloc, Layout};
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, Ordering};

const HEAP_BYTES: usize = 256 * 1024;
const HEADER_SIZE: usize = core::mem::size_of::<BlockHeader>();
const MIN_SPLIT_REMAINDER: usize = HEADER_SIZE + 16;

#[repr(C, align(16))]
struct BlockHeader {
    size: usize,
    is_free: bool,
    next: *mut BlockHeader,
}

#[repr(C, align(16))]
struct AlignedHeap([u8; HEAP_BYTES]);

/// Fixed-arena coalescing free-list allocator backing `#![no_std]` WASM guest scripts.
///
/// Reuses freed blocks cleanly across repeated `ae_describe_properties`,
/// `ae_serialize_fields`, and per-frame queries without leaking guest heap space.
pub struct WasmHeapAllocator {
    heap: UnsafeCell<AlignedHeap>,
    head: UnsafeCell<*mut BlockHeader>,
    initialized: AtomicBool,
}

// WebAssembly guest execution inside Aeon Engine is strictly single-threaded per VM instance.
unsafe impl Sync for WasmHeapAllocator {}

impl Default for WasmHeapAllocator {
    fn default() -> Self {
        Self::new()
    }
}

impl WasmHeapAllocator {
    /// Creates an uninitialized [`WasmHeapAllocator`] backed by a static 256 KiB arena.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            heap: UnsafeCell::new(AlignedHeap([0_u8; HEAP_BYTES])),
            head: UnsafeCell::new(core::ptr::null_mut()),
            initialized: AtomicBool::new(false),
        }
    }

    unsafe fn ensure_init(&self) -> *mut BlockHeader {
        if !self.initialized.load(Ordering::Relaxed) {
            let base = unsafe { (*self.heap.get()).0.as_mut_ptr() }.cast::<BlockHeader>();
            unsafe {
                base.write(BlockHeader {
                    size: HEAP_BYTES - HEADER_SIZE,
                    is_free: true,
                    next: core::ptr::null_mut(),
                });
                *self.head.get() = base;
            }
            self.initialized.store(true, Ordering::Release);
        }
        unsafe { *self.head.get() }
    }
}

unsafe impl GlobalAlloc for WasmHeapAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let req_size = layout.size().max(1);
        let align = layout.align().max(16);
        let mut cur = unsafe { self.ensure_init() };

        while !cur.is_null() {
            let block = unsafe { &mut *cur };
            if block.is_free {
                let data_start = (cur as usize) + HEADER_SIZE;
                let aligned_start = (data_start + align - 1) & !(align - 1);
                let align_pad = aligned_start - data_start;
                let total_needed = align_pad.saturating_add(req_size);

                if block.size >= total_needed {
                    if align_pad == 0 && block.size >= total_needed + MIN_SPLIT_REMAINDER {
                        let next_addr = data_start + total_needed;
                        let rem_block = next_addr as *mut BlockHeader;
                        unsafe {
                            rem_block.write(BlockHeader {
                                size: block.size - total_needed - HEADER_SIZE,
                                is_free: true,
                                next: block.next,
                            });
                        }
                        block.size = total_needed;
                        block.next = rem_block;
                    }
                    block.is_free = false;
                    return aligned_start as *mut u8;
                }
            }
            cur = block.next;
        }
        core::ptr::null_mut()
    }

    unsafe fn dealloc(&self, ptr: *mut u8, _layout: Layout) {
        if ptr.is_null() {
            return;
        }
        let target_addr = ptr as usize;
        let mut cur = unsafe { *self.head.get() };
        while !cur.is_null() {
            let block = unsafe { &mut *cur };
            let data_start = (cur as usize) + HEADER_SIZE;
            let data_end = data_start + block.size;
            if target_addr >= data_start && target_addr < data_end {
                block.is_free = true;
                break;
            }
            cur = block.next;
        }

        // Coalesce adjacent free blocks in one linear sweep.
        let mut node = unsafe { *self.head.get() };
        while !node.is_null() {
            let b = unsafe { &mut *node };
            if b.is_free && !b.next.is_null() {
                let next_ref = unsafe { &*b.next };
                let expected_next_addr = (node as usize) + HEADER_SIZE + b.size;
                if next_ref.is_free && (b.next as usize) == expected_next_addr {
                    b.size += HEADER_SIZE + next_ref.size;
                    b.next = next_ref.next;
                    continue;
                }
            }
            node = b.next;
        }
    }
}

/// Default `#![no_std]` WASM panic handler: logs the trap via host FFI and executes `unreachable`.
#[cfg(target_arch = "wasm32")]
pub fn on_wasm_panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    crate::gameplay::log_error("Guest WASM script panicked");
    core::arch::wasm32::unreachable();
}

/// Host-architecture stub for tests compiling against `aeon_wasm_sdk`.
#[cfg(not(target_arch = "wasm32"))]
pub fn on_wasm_panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    loop {
        core::hint::spin_loop();
    }
}
