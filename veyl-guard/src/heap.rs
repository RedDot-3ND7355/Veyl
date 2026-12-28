use std::{
    alloc::{GlobalAlloc, Layout, System},
    hint::black_box,
};

/// The system's allocator, except that memory is wiped before it is given
/// back. That covers copies made by libraries which do not wipe their own,
/// such as text on its way to the screen.
pub struct WipingHeap;

// SAFETY: hands everything on to `System`. Wiping stays within the block that
// is being freed, which the caller no longer uses. `realloc` is left at its
// default, which goes through `alloc` and `dealloc` and so wipes the old block.
unsafe impl GlobalAlloc for WipingHeap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe {
            ptr.write_bytes(0, layout.size());
            // Without this the compiler may drop a write that nobody reads.
            System.dealloc(black_box(ptr), layout);
        }
    }
}
