use core::mem::ManuallyDrop;
use core::ops::Range;
use core::ptr;

use crate::{Error, Protection, Result, os, page, util};

/// A handle to an owned region of memory.
///
/// This handle does not dereference to a slice, since the underlying memory may
/// have been created with [`Protection::NONE`].
pub struct Allocation {
  base: *const (),
  size: usize,
}

impl Allocation {
  /// Returns a pointer to the allocation's base address.
  ///
  /// The address is always aligned to the operating system's page size.
  #[inline(always)]
  pub fn as_ptr<T>(&self) -> *const T {
    self.base.cast()
  }

  /// Returns a mutable pointer to the allocation's base address.
  #[inline(always)]
  pub fn as_mut_ptr<T>(&mut self) -> *mut T {
    self.base.cast_mut().cast()
  }

  /// Returns two raw pointers spanning the allocation's address space.
  ///
  /// The returned range is half-open, which means that the end pointer points
  /// one past the last element of the allocation. This way, an empty allocation
  /// is represented by two equal pointers, and the difference between the two
  /// pointers represents the size of the allocation.
  #[inline(always)]
  pub fn as_ptr_range<T>(&self) -> Range<*const T> {
    let range = self.as_range();
    ptr::with_exposed_provenance::<T>(range.start)..ptr::with_exposed_provenance::<T>(range.end)
  }

  /// Returns two mutable raw pointers spanning the allocation's address space.
  #[inline(always)]
  pub fn as_mut_ptr_range<T>(&mut self) -> Range<*mut T> {
    let range = self.as_range();
    ptr::with_exposed_provenance_mut::<T>(range.start)
      ..ptr::with_exposed_provenance_mut::<T>(range.end)
  }

  /// Returns a range spanning the allocation's address space.
  #[inline(always)]
  pub fn as_range(&self) -> Range<usize> {
    let start = self.base.addr();
    start..start.saturating_add(self.size)
  }

  /// Returns the size of the allocation in bytes.
  ///
  /// The size is always aligned to a multiple of the operating system's page
  /// size.
  #[inline(always)]
  pub fn len(&self) -> usize {
    self.size
  }

  /// Returns whether the allocation is empty.
  #[inline(always)]
  pub fn is_empty(&self) -> bool {
    self.size == 0
  }

  /// Decomposes an `Allocation` into its raw components: `(pointer, length)`.
  ///
  /// After calling this function, the caller is responsible for freeing the
  /// underlying allocation.
  ///
  /// To reconstruct an `Allocation` from raw components, see
  /// [`Self::from_raw_parts`].
  #[inline]
  pub fn into_raw_parts<T>(self) -> (*mut T, usize) {
    let mut this = ManuallyDrop::new(self);
    (this.as_mut_ptr(), this.len())
  }

  /// Creates an `Allocation` directly from a raw pointer and length.
  ///
  /// To decompose an `Allocation` into raw components, see
  /// [`Self::into_raw_parts`].
  ///
  /// # Safety
  ///
  /// The caller must guarantee that `ptr` and `length` came from a valid
  /// [`Self::into_raw_parts`] call (or an equivalent OS mapping that can be
  /// freed by the platform release routine) and have not already been freed.
  #[inline(always)]
  pub unsafe fn from_raw_parts<T>(ptr: *mut T, length: usize) -> Self {
    Self {
      base: ptr.cast(),
      size: length,
    }
  }
}

impl Drop for Allocation {
  #[inline]
  fn drop(&mut self) {
    let result = unsafe { os::free(self.base, self.size) };
    debug_assert!(result.is_ok(), "freeing region: {:?}", result);
  }
}

/// Allocates one or more pages of memory, with a defined protection.
///
/// This function provides a very simple interface for allocating anonymous
/// virtual pages. The allocation address will be decided by the operating
/// system.
///
/// # Parameters
///
/// - The size may not be zero.
/// - The size is rounded up to the closest page boundary.
///
/// # Errors
///
/// - If an interaction with the underlying operating system fails, an error
///   will be returned.
/// - If size is zero, [`Error::InvalidParameter`] will be returned.
///
/// # OS-Specific Behavior
///
/// On NetBSD pages will be allocated without PaX memory protection restrictions
/// (i.e. pages will be allowed to be modified to any combination of `RWX`).
///
/// On Windows, allocating with [`Protection::NONE`] reserves address space
/// without committing physical pages.
///
/// # Examples
///
/// ```
/// # fn main() -> region::Result<()> {
/// # if cfg!(any(target_arch = "x86", target_arch = "x86_64"))
/// #   && !cfg!(any(target_os = "openbsd", target_os = "netbsd")) {
/// use region::Protection;
/// let ret5 = [0xB8, 0x05, 0x00, 0x00, 0x00, 0xC3u8];
///
/// let memory = region::alloc(100, Protection::READ_WRITE_EXECUTE)?;
/// let slice = unsafe {
///   core::slice::from_raw_parts_mut(memory.as_ptr::<u8>().cast_mut(), memory.len())
/// };
///
/// slice[..6].copy_from_slice(&ret5);
/// let x: extern "C" fn() -> i32 = unsafe { core::mem::transmute(slice.as_ptr()) };
///
/// assert_eq!(x(), 5);
/// # }
/// # Ok(())
/// # }
/// ```
#[inline]
pub fn alloc(size: usize, protection: Protection) -> Result<Allocation> {
  if size == 0 {
    return Err(Error::InvalidParameter("size"));
  }

  let size = page::ceil(ptr::without_provenance::<()>(size)).addr();

  unsafe {
    let base = os::alloc(ptr::null::<()>(), size, protection)?;
    Ok(Allocation { base, size })
  }
}

/// Allocates one or more pages of memory, at a specific address, with a defined
/// protection.
///
/// Existing mappings are never replaced. If any part of the range is already
/// mapped, an error is returned.
///
/// The returned allocation is not guaranteed to reside at the requested
/// address. For example, on Windows, new allocations outside already-reserved
/// memory are aligned to the OS allocation granularity (typically 64 KiB).
///
/// # Implementation
///
/// This function is implemented using `VirtualAlloc` on Windows, and `mmap`
/// (without replacing existing mappings) on POSIX.
///
/// # Parameters
///
/// - The address is rounded down to the closest page boundary. If this results in
///   a null address, the operating system decides the address, as for [`alloc()`].
/// - The size may not be zero.
/// - The size is rounded up to the closest page boundary, relative to the
///   address.
///
/// # Errors
///
/// - If an interaction with the underlying operating system fails, an error
///   will be returned.
/// - If the range is already in use, or the operating system cannot allocate
///   memory at the address, an error will be returned.
/// - If size is zero, or the range exceeds the address space,
///   [`Error::InvalidParameter`] will be returned.
#[inline]
pub fn alloc_at<T>(address: *const T, size: usize, protection: Protection) -> Result<Allocation> {
  let (address, size) = util::round_to_page_boundaries(address, size)?;

  unsafe {
    let base = os::alloc(address.cast(), size, protection)?;
    Ok(Allocation { base, size })
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn alloc_size_is_aligned_to_page_size() -> Result<()> {
    let memory = alloc(1, Protection::NONE)?;
    assert_eq!(memory.len(), page::size());
    Ok(())
  }

  #[test]
  fn alloc_rejects_empty_allocation() {
    assert!(matches!(
      alloc(0, Protection::NONE),
      Err(Error::InvalidParameter(_))
    ));
  }

  #[test]
  fn alloc_obtains_correct_properties() -> Result<()> {
    let memory = alloc(1, Protection::READ_WRITE)?;

    let region = crate::query(memory.as_ptr::<()>())?;
    assert_eq!(region.protection(), Protection::READ_WRITE);
    assert!(region.len() >= memory.len());
    assert!(!region.is_guarded());
    assert!(!region.is_shared());
    assert!(region.is_committed());

    Ok(())
  }

  #[test]
  #[cfg(not(target_os = "netbsd"))]
  fn alloc_frees_memory_when_dropped() -> Result<()> {
    // Designing these tests can be quite tricky sometimes. When a page is
    // allocated and then released, a subsequent `query` may allocate memory in
    // the same location that has just been freed. For instance, NetBSD's
    // kinfo_getvmmap uses `mmap` internally, which can lead to potentially
    // confusing outcomes. Retain several buffer regions so any memory allocated
    // indirectly through `query` occupies a separate location in memory.
    let buffers = (0..8)
      .map(|_| alloc(1, Protection::READ_WRITE))
      .collect::<Result<alloc::vec::Vec<_>>>()?;
    // Tests run concurrently, so another thread may map memory at the freed
    // address before it is queried. Retry to rule out such a race.
    let mut query = Ok(crate::Region::default());
    for _ in 0..16 {
      let start = alloc(1, Protection::READ_WRITE)?;
      let base = start.as_ptr::<()>();
      drop(start);

      query = crate::query(base);
      if matches!(query, Err(Error::UnmappedRegion)) {
        return Ok(());
      }
    }

    panic!(
      "expected unmapped region after free, got {query:?}; retained {} buffers",
      buffers.len()
    );
  }

  #[test]
  fn alloc_can_allocate_unused_region() -> Result<()> {
    alloc_at_freed_page(Protection::READ_WRITE)
  }

  #[test]
  #[cfg(not(any(target_os = "openbsd", target_os = "netbsd")))]
  fn alloc_can_allocate_unused_executable_region() -> Result<()> {
    alloc_at_freed_page(Protection::READ_WRITE_EXECUTE)
  }

  fn alloc_at_freed_page(protection: Protection) -> Result<()> {
    // Tests run concurrently, so another thread may map the freed page before
    // it is requested. Retry to rule out such a race.
    let mut attempts = alloc::vec::Vec::new();
    for _ in 0..16 {
      let base = alloc(1, Protection::NONE)?.as_ptr::<()>();
      match alloc_at(base, 1, protection) {
        Ok(memory) => {
          assert_eq!(memory.as_ptr(), base);
          return Ok(());
        }
        Err(error) => attempts.push(error),
      }
    }

    panic!("expected a freed page to be available, got {attempts:?}");
  }

  #[test]
  fn alloc_at_does_not_replace_mapped_memory() -> Result<()> {
    let pz = page::size();
    let mut memory = alloc(pz * 3, Protection::READ_WRITE)?;
    let base = memory.as_mut_ptr::<u8>();
    let size = memory.len();
    unsafe { base.write_bytes(0xAA, size) };

    // Within, across the start, across the end & around the mapped memory
    for (address, size) in [
      (base.wrapping_add(pz), pz),
      (base.wrapping_sub(pz), pz * 2),
      (base.wrapping_add(pz * 2), pz * 2),
      (base.wrapping_sub(pz), pz * 5),
    ] {
      assert!(alloc_at(address, size, Protection::READ_WRITE).is_err());
    }

    let bytes = unsafe { core::slice::from_raw_parts(base, size) };
    assert!(bytes.iter().all(|byte| *byte == 0xAA));
    Ok(())
  }

  #[test]
  fn alloc_at_rejects_range_exceeding_address_space() -> Result<()> {
    let memory = alloc(1, Protection::NONE)?;
    let address = memory.as_ptr::<u8>().wrapping_add(1);

    assert!(matches!(
      alloc_at(address, usize::MAX, Protection::NONE),
      Err(Error::InvalidParameter("size"))
    ));
    Ok(())
  }

  #[test]
  #[cfg(not(any(target_os = "openbsd", target_os = "netbsd")))]
  fn alloc_can_allocate_executable_region() -> Result<()> {
    let memory = alloc(1, Protection::WRITE_EXECUTE)?;
    assert_eq!(memory.len(), page::size());
    Ok(())
  }

  #[test]
  #[cfg(all(windows, target_pointer_width = "64"))]
  fn alloc_can_reserve_large_parts_of_address_space() -> Result<()> {
    // Request 1 TB of address space
    let base = alloc(1 << 40, Protection::NONE)?.as_ptr::<()>();
    // We should be able to partially commit these pages
    let memory = alloc_at(base, 1, Protection::READ_WRITE)?;
    assert_eq!(memory.as_ptr(), base);
    Ok(())
  }
}
