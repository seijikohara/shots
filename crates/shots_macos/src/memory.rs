//! Returns the memory of large images to macOS.

use std::{
    alloc::{GlobalAlloc, Layout, System},
    ptr,
};

use libc::{MAP_ANON, MAP_FAILED, MAP_PRIVATE, PROT_READ, PROT_WRITE, mmap, munmap};

/// The smallest block that gets its own pages. Only images are this large.
const MIN_MAPPED_SIZE: usize = 1024 * 1024;
/// The size of a page on a Mac with Apple silicon.
const PAGE_SIZE: usize = 16 * 1024;

/// An allocator that gives the memory of an image back when the image is gone.
///
/// The allocator of macOS keeps large blocks after their release. A menu bar app
/// would therefore keep the memory of its last screenshots until macOS runs out
/// of memory. This allocator requests the pages of large blocks directly from
/// the kernel. All other blocks come from the allocator of macOS.
#[derive(Clone, Copy, Debug)]
pub struct ImageAllocator;

// SAFETY: Each block comes either from `System` or from `mmap`. The size and the
// alignment decide this, and both are the same during the release of the block.
// No function panics.
unsafe impl GlobalAlloc for ImageAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if is_mapped(layout) {
            map(layout.size())
        } else {
            // SAFETY: The caller guarantees a layout with a size.
            unsafe { System.alloc(layout) }
        }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if is_mapped(layout) {
            // The kernel fills new pages with zeros.
            map(layout.size())
        } else {
            // SAFETY: The caller guarantees a layout with a size.
            unsafe { System.alloc_zeroed(layout) }
        }
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        if is_mapped(layout) {
            // SAFETY: The block has pages from `map`, and nobody uses them.
            unsafe { unmap(block, layout.size()) };
        } else {
            // SAFETY: The block comes from `System` and has this layout.
            unsafe { System.dealloc(block, layout) };
        }
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: The caller guarantees that the new size is valid for the
        // alignment.
        let new_layout = unsafe { Layout::from_size_align_unchecked(new_size, layout.align()) };
        match (is_mapped(layout), is_mapped(new_layout)) {
            // SAFETY: The block comes from `System` and has this layout.
            (false, false) => unsafe { System.realloc(block, layout, new_size) },
            (true, true) if pages(new_size) <= pages(layout.size()) => {
                let unused = pages(layout.size()) - pages(new_size);
                if unused > 0 {
                    // SAFETY: The pages after the new end belong to the block,
                    // and nobody uses them.
                    unsafe { unmap(block.add(pages(new_size)), unused) };
                }
                block
            }
            _ => {
                // SAFETY: The new layout has a size. The old block has at least
                // the copied bytes, and the new block is a different one.
                unsafe {
                    let new_block = self.alloc(new_layout);
                    if !new_block.is_null() {
                        ptr::copy_nonoverlapping(block, new_block, layout.size().min(new_size));
                        self.dealloc(block, layout);
                    }
                    new_block
                }
            }
        }
    }
}

/// Returns whether a block has its own pages.
const fn is_mapped(layout: Layout) -> bool {
    layout.size() >= MIN_MAPPED_SIZE && layout.align() <= PAGE_SIZE
}

/// Returns the number of bytes in the pages of a block. A valid layout is too
/// small for an overflow.
const fn pages(size: usize) -> usize {
    size.next_multiple_of(PAGE_SIZE)
}

/// Requests pages from the kernel. Returns null if there is no memory.
fn map(size: usize) -> *mut u8 {
    const NO_FILE: i32 = -1;
    // SAFETY: The kernel selects a free address, so the call changes no existing
    // memory.
    let block = unsafe {
        mmap(
            ptr::null_mut(),
            pages(size),
            PROT_READ | PROT_WRITE,
            MAP_PRIVATE | MAP_ANON,
            NO_FILE,
            0,
        )
    };
    if block == MAP_FAILED {
        ptr::null_mut()
    } else {
        block.cast()
    }
}

/// Returns pages to the kernel.
///
/// # Safety
///
/// The pages come from [`map`], and nobody uses them.
unsafe fn unmap(block: *mut u8, size: usize) {
    // SAFETY: The caller guarantees that nobody uses the pages.
    let result = unsafe { munmap(block.cast(), pages(size)) };
    debug_assert_eq!(result, 0, "the pages exist");
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALIGNMENT: usize = 16;

    fn layout(size: usize) -> Layout {
        Layout::from_size_align(size, ALIGNMENT).unwrap()
    }

    /// Returns whether the first page of a block uses memory.
    fn uses_memory(block: *mut u8) -> bool {
        let mut state = 0;
        // SAFETY: `mincore` reads no memory of the block, and the result of one
        // page needs one byte.
        let result = unsafe { libc::mincore(block.cast(), PAGE_SIZE, &raw mut state) };
        assert_eq!(result, 0);
        i32::from(state) & libc::MINCORE_INCORE != 0
    }

    #[test]
    fn a_released_image_leaves_no_memory() {
        let layout = layout(MIN_MAPPED_SIZE * 4);
        // SAFETY: The block has the size of the layout until its release.
        unsafe {
            let block = ImageAllocator.alloc(layout);
            block.write_bytes(7, layout.size());
            assert!(uses_memory(block));
            ImageAllocator.dealloc(block, layout);
            assert!(!uses_memory(block));
        }
    }

    #[test]
    fn a_large_block_starts_with_zeros() {
        let layout = layout(MIN_MAPPED_SIZE + 5);
        // SAFETY: The block has the size of the layout until its release.
        unsafe {
            let block = ImageAllocator.alloc_zeroed(layout);
            let bytes = std::slice::from_raw_parts(block, layout.size());
            assert!(bytes.iter().all(|byte| *byte == 0));
            ImageAllocator.dealloc(block, layout);
        }
    }

    #[test]
    fn a_block_keeps_its_content_with_each_new_size() {
        let sizes = [
            100,
            MIN_MAPPED_SIZE - 1,
            MIN_MAPPED_SIZE,
            MIN_MAPPED_SIZE + 1,
            MIN_MAPPED_SIZE * 3,
            MIN_MAPPED_SIZE * 2 + 17,
            MIN_MAPPED_SIZE - 9,
            64,
        ];
        let mut current = layout(50);
        // SAFETY: Each block has the size of `current` until its release.
        unsafe {
            let mut block = ImageAllocator.alloc(current);
            for size in sizes {
                for index in 0..current.size() {
                    block.add(index).write(index as u8);
                }
                block = ImageAllocator.realloc(block, current, size);
                let kept = std::slice::from_raw_parts(block, size.min(current.size()));
                assert!(kept.iter().enumerate().all(|(i, byte)| *byte == i as u8));
                current = layout(size);
            }
            ImageAllocator.dealloc(block, current);
        }
    }

    #[test]
    fn a_block_with_a_large_alignment_is_aligned() {
        let layout = Layout::from_size_align(MIN_MAPPED_SIZE, PAGE_SIZE * 4).unwrap();
        // SAFETY: The block has the size of the layout until its release.
        unsafe {
            let block = ImageAllocator.alloc(layout);
            assert_eq!(block.addr() % layout.align(), 0);
            ImageAllocator.dealloc(block, layout);
        }
    }
}
