//! Memory for secrets that stays out of the swap file.

use std::{
    collections::BTreeMap,
    ops::{Deref, DerefMut},
    ptr::NonNull,
    slice,
    sync::{Mutex, MutexGuard, PoisonError},
};

/// Bytes kept in memory that is never written to disk, and wiped when dropped.
///
/// If the system refuses to lock the memory, for instance because of a limit,
/// it still works, as ordinary memory that is wiped.
pub struct Locked {
    at: NonNull<u8>,
    len: usize,
    /// Size of the slot, a power of two.
    slot: usize,
}

// SAFETY: a slot has exactly one owner, like the contents of a Box.
unsafe impl Send for Locked {}
unsafe impl Sync for Locked {}

const REGION: usize = 64 * 1024;
const SMALLEST: usize = 32;

/// Free slots, by size. Regions are never returned: a password manager uses a
/// little, again and again.
static FREE: Mutex<BTreeMap<usize, Vec<usize>>> = Mutex::new(BTreeMap::new());

fn free() -> MutexGuard<'static, BTreeMap<usize, Vec<usize>>> {
    FREE.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Locked {
    /// `len` zero bytes.
    pub fn zeroed(len: usize) -> Self {
        let slot = len.max(SMALLEST).next_power_of_two();
        let mut free = free();
        let slots = free.entry(slot).or_default();
        if slots.is_empty() {
            let size = slot.max(REGION);
            let start = sys::reserve(size).as_ptr() as usize;
            slots.extend((start..start + size).step_by(slot));
        }
        let at = slots.pop().expect("just filled") as *mut u8;
        // Fresh and returned slots are both all zeros.
        Self { at: NonNull::new(at).expect("reserve never gives null"), len, slot }
    }

    pub fn copy_of(bytes: &[u8]) -> Self {
        let mut new = Self::zeroed(bytes.len());
        new.copy_from_slice(bytes);
        new
    }
}

impl Deref for Locked {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        // SAFETY: `at` points to `slot >= len` initialised bytes that we own.
        unsafe { slice::from_raw_parts(self.at.as_ptr(), self.len) }
    }
}

impl DerefMut for Locked {
    fn deref_mut(&mut self) -> &mut [u8] {
        // SAFETY: as above, and `&mut self` makes it the only reference.
        unsafe { slice::from_raw_parts_mut(self.at.as_ptr(), self.len) }
    }
}

impl Clone for Locked {
    fn clone(&self) -> Self {
        Self::copy_of(self)
    }
}

impl Drop for Locked {
    fn drop(&mut self) {
        for i in 0..self.len {
            // SAFETY: within the slot. Volatile, so it is not optimised away.
            unsafe { self.at.as_ptr().add(i).write_volatile(0) };
        }
        free().entry(self.slot).or_default().push(self.at.as_ptr() as usize);
    }
}

#[cfg(unix)]
mod sys {
    use std::{alloc::handle_alloc_error, alloc::Layout, ptr::NonNull};

    /// Zeroed pages, locked if possible.
    pub fn reserve(size: usize) -> NonNull<u8> {
        // SAFETY: asks for new pages at no particular address, then only
        // changes how the system treats those same pages.
        unsafe {
            let at = libc::mmap(
                std::ptr::null_mut(),
                size,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANON,
                -1,
                0,
            );
            if at == libc::MAP_FAILED {
                handle_alloc_error(Layout::from_size_align(size, 4096).expect("small"));
            }
            libc::mlock(at, size);
            #[cfg(target_os = "linux")]
            libc::madvise(at, size, libc::MADV_DONTDUMP);
            NonNull::new(at.cast()).expect("mapped")
        }
    }
}

#[cfg(windows)]
mod sys {
    use std::{alloc::handle_alloc_error, alloc::Layout, ptr::NonNull};
    use windows_sys::Win32::System::{
        Memory::{
            GetProcessWorkingSetSizeEx, SetProcessWorkingSetSizeEx, VirtualAlloc, VirtualLock,
            MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE,
        },
        Threading::GetCurrentProcess,
    };

    /// Zeroed pages, locked if possible.
    pub fn reserve(size: usize) -> NonNull<u8> {
        // SAFETY: as for unix.
        unsafe {
            let at = VirtualAlloc(std::ptr::null(), size, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
            let Some(at) = NonNull::new(at.cast::<u8>()) else {
                handle_alloc_error(Layout::from_size_align(size, 4096).expect("small"));
            };
            // A program may lock only as much as its guaranteed share of
            // memory, which is tiny by default. Raise it by what this needs.
            let me = GetCurrentProcess();
            let (mut min, mut max, mut flags) = (0, 0, 0);
            if GetProcessWorkingSetSizeEx(me, &mut min, &mut max, &mut flags) != 0 {
                SetProcessWorkingSetSizeEx(me, min + size, max + size, flags);
            }
            VirtualLock(at.as_ptr().cast(), size);
            at
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_are_separate_and_come_back_empty() {
        let mut all: Vec<Locked> = (0..5000).map(|i| Locked::copy_of(&[i as u8; 40])).collect();
        all[7][0] = 99;
        assert!(all.iter().enumerate().all(|(i, l)| l[1..] == [i as u8; 39]));
        assert_eq!(all[8][0], 8);
        drop(all);
        assert!((0..5000).all(|_| *Locked::zeroed(40) == [0; 40]));
    }

    #[test]
    fn empty_and_large_both_work() {
        assert!(Locked::zeroed(0).is_empty());
        let big = Locked::copy_of(&vec![7; 300_000]);
        assert_eq!(big.clone().len(), 300_000);
        assert!(big.iter().all(|b| *b == 7));
    }
}
