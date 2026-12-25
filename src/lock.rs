use crate::{Result, os, util};

/// Locks one or more memory regions in RAM.
///
/// Memory pages within the address range stay resident in RAM except in special
/// cases such as hibernation or severe memory pressure. Returns a
/// [`LockGuard`], which [`unlock`]s the affected regions when dropped.
///
/// # Parameters
///
/// - The range is `[address, address + size)`
/// - The address is rounded down to the closest page boundary.
/// - The size may not be zero.
/// - The size is rounded up to the closest page boundary, relative to the
///   address.
///
/// # Errors
///
/// - If an interaction with the underlying operating system fails, an error
///   will be returned.
/// - If size is zero, or the range exceeds the address space,
///   [`Error::InvalidParameter`](crate::Error::InvalidParameter) will be
///   returned.
///
/// # Examples
///
/// ```
/// # fn main() -> region::Result<()> {
/// let data = [0; 100];
/// let _guard = region::lock(data.as_ptr(), data.len())?;
/// # Ok(())
/// # }
/// ```
#[inline]
pub fn lock<T>(address: *const T, size: usize) -> Result<LockGuard> {
  let (address, size) = util::round_to_page_boundaries(address, size)?;
  os::lock(address.cast(), size).map(|_| LockGuard::new(address, size))
}

/// Unlocks one or more memory regions from RAM.
///
/// Prefer [`lock`] with [`LockGuard`] when possible. This function is marked
/// `unsafe` because unlocking arbitrary pages can reverse another caller's
/// intentional locking and introduce paging hazards for critical data.
///
/// # Parameters
///
/// - The range is `[address, address + size)`
/// - The address is rounded down to the closest page boundary.
/// - The size may not be zero.
/// - The size is rounded up to the closest page boundary, relative to the
///   address.
///
/// # Errors
///
/// - If an interaction with the underlying operating system fails, an error
///   will be returned.
/// - If size is zero, or the range exceeds the address space,
///   [`Error::InvalidParameter`](crate::Error::InvalidParameter) will be
///   returned.
///
/// # Safety
///
/// The caller must ensure the range is intentionally unlockable. On many
/// platforms, locking is tracked per page rather than per allocation, so
/// unlocking one mapping may unlock another mapping that shares the same page.
#[inline]
pub unsafe fn unlock<T>(address: *const T, size: usize) -> Result<()> {
  let (address, size) = util::round_to_page_boundaries(address, size)?;
  os::unlock(address.cast(), size)
}

/// An RAII guard for a scoped memory lock.
///
/// When this guard is dropped, the locked memory range is unlocked.
#[must_use]
pub struct LockGuard {
  address: *const (),
  size: usize,
}

impl LockGuard {
  #[inline(always)]
  fn new<T>(address: *const T, size: usize) -> Self {
    Self {
      address: address.cast(),
      size,
    }
  }
}

impl Drop for LockGuard {
  #[inline]
  fn drop(&mut self) {
    let result = os::unlock(self.address, self.size);
    debug_assert!(result.is_ok(), "unlocking region: {:?}", result);
  }
}

unsafe impl Send for LockGuard {}
unsafe impl Sync for LockGuard {}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::tests::util::alloc_pages;
  use crate::{Error, Protection, page};
  use core::mem;

  #[test]
  fn lock_mapped_pages_succeeds() -> Result<()> {
    let map = alloc_pages(&[Protection::READ_WRITE]);
    let _guard = lock(map.as_ptr(), page::size())?;
    Ok(())
  }

  #[test]
  fn unlock_mapped_pages_succeeds() -> Result<()> {
    let map = alloc_pages(&[Protection::READ_WRITE]);
    mem::forget(lock(map.as_ptr(), page::size())?);
    unsafe { unlock(map.as_ptr(), page::size()) }
  }

  #[test]
  fn lock_and_unlock_reject_range_exceeding_address_space() {
    let map = alloc_pages(&[Protection::READ_WRITE]);
    let address = unsafe { map.as_ptr().add(1) };

    assert!(matches!(
      lock(address, usize::MAX),
      Err(Error::InvalidParameter("size"))
    ));
    assert!(matches!(
      unsafe { unlock(address, usize::MAX) },
      Err(Error::InvalidParameter("size"))
    ));
  }
}
