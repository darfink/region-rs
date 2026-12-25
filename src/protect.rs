use alloc::vec::Vec;
use core::ops::Range;

use crate::{Protection, QueryIter, Region, Result, os, util};

/// Changes the memory protection of one or more pages.
///
/// The address range may overlap one or more pages, and if so, all pages
/// spanning the range will be modified. The previous protection flags are not
/// preserved (if you desire to preserve the protection flags, use
/// [`protect_with_handle`]).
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
/// This function can violate memory safety in a myriad of ways. Read-only memory
/// can become writable, the executable properties of code segments can be
/// removed, etc.
///
/// # Examples
///
/// - Make an array of x86 assembly instructions executable.
///
/// ```
/// # fn main() -> region::Result<()> {
/// # if cfg!(any(target_arch = "x86", target_arch = "x86_64"))
/// #   && !cfg!(any(target_os = "openbsd", target_os = "netbsd")) {
/// use region::Protection;
/// let ret5 = [0xB8, 0x05, 0x00, 0x00, 0x00, 0xC3u8];
///
/// let x: extern "C" fn() -> i32 = unsafe {
///   region::protect(ret5.as_ptr(), ret5.len(), region::Protection::READ_WRITE_EXECUTE)?;
///   core::mem::transmute(ret5.as_ptr())
/// };
///
/// assert_eq!(x(), 5);
/// # }
/// # Ok(())
/// # }
/// ```
#[inline]
pub unsafe fn protect<T>(address: *const T, size: usize, protection: Protection) -> Result<()> {
  let (address, size) = util::round_to_page_boundaries(address, size)?;
  unsafe { os::protect(address.cast(), size, protection) }
}

/// Temporarily changes the memory protection of one or more pages.
///
/// The address range may overlap one or more pages, and if so, all pages within
/// the range will be modified. The protection flag for each page will be reset
/// once the handle is dropped. To conditionally prevent a reset, use
/// [`core::mem::forget`].
///
/// This function uses [`query_range`](crate::query_range) internally and is
/// therefore less performant than [`protect`]. Use this function only if you
/// need to reapply the memory protection flags of one or more regions after
/// operations.
///
/// # Guard
///
/// Bind the returned guard to a named variable (such as `_guard`), not `_`.
/// Assigning to `_` drops the [`ProtectGuard`] immediately and restores the
/// previous permissions right away:
///
/// ```ignore
/// let _ = protect_with_handle(...);      // Pages are reset immediately
/// let _guard = protect_with_handle(...); // Pages are reset when `_guard` drops
/// ```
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
/// See [`protect`].
#[allow(clippy::missing_inline_in_public_items)]
pub unsafe fn protect_with_handle<T>(
  address: *const T,
  size: usize,
  protection: Protection,
) -> Result<ProtectGuard> {
  let (address, size) = util::round_to_page_boundaries(address, size)?;

  // Preserve the current regions' flags
  let mut regions = QueryIter::new(address, size)?.collect::<Result<Vec<_>>>()?;

  // Apply the desired protection flags
  unsafe { protect(address, size, protection)? };

  let range = address.addr()..address.addr().saturating_add(size);
  clamp_regions(&mut regions, range);

  Ok(ProtectGuard::new(regions))
}

/// Limits regions to the parts within a range, and removes any without one.
fn clamp_regions(regions: &mut Vec<Region>, range: Range<usize>) {
  for region in regions.iter_mut() {
    let start = region.as_range().start.max(range.start);
    let end = region.as_range().end.min(range.end);
    region.base = core::ptr::with_exposed_provenance(start);
    region.size = end.saturating_sub(start);
  }

  // OpenBSD can report empty regions, which cannot be protected
  regions.retain(|region| !region.is_empty());
}

/// An RAII guard for a scoped protection change.
///
/// When this guard is dropped, each affected region's previous protection is
/// restored.
#[must_use]
pub struct ProtectGuard {
  regions: Vec<Region>,
}

impl ProtectGuard {
  #[inline(always)]
  fn new(regions: Vec<Region>) -> Self {
    Self { regions }
  }
}

impl Drop for ProtectGuard {
  #[inline]
  fn drop(&mut self) {
    let result = self
      .regions
      .iter()
      .try_for_each(|region| unsafe { protect(region.base, region.size, region.protection) });
    debug_assert!(result.is_ok(), "restoring region protection: {:?}", result);
  }
}

unsafe impl Send for ProtectGuard {}
unsafe impl Sync for ProtectGuard {}

#[cfg(test)]
#[allow(invalid_reference_casting)]
mod tests {
  use super::*;
  use crate::tests::util::alloc_pages;
  use crate::{Error, page, query, query_range};
  use core::ptr;

  #[test]
  fn protect_null_fails() {
    assert!(unsafe { protect(ptr::null::<()>(), 0, Protection::NONE) }.is_err());
  }

  #[test]
  #[cfg(not(any(
    target_os = "openbsd",
    target_os = "netbsd",
    all(target_vendor = "apple", target_arch = "aarch64")
  )))]
  fn protect_can_alter_text_segments() {
    let mut stub = protect_can_alter_text_segments as fn();
    let address = (&raw mut stub).cast::<u8>();
    unsafe {
      protect(address, 1, Protection::READ_WRITE_EXECUTE).unwrap();
      *address = 0x90;
    }
  }

  #[test]
  fn protect_updates_both_pages_for_straddling_range() -> Result<()> {
    let pz = page::size();

    // Create a page boundary with different protection flags in the upper and
    // lower span, so the intermediate region sizes are fixed to one page.
    let map = alloc_pages(&[
      Protection::READ,
      Protection::READ_EXECUTE,
      Protection::READ_WRITE,
      Protection::READ,
    ]);

    let exec_page = unsafe { map.as_ptr().add(pz) };
    let exec_page_end = unsafe { exec_page.add(pz - 1) };

    // Change the protection over two page boundaries
    unsafe {
      protect(exec_page_end, 2, Protection::NONE)?;
    }

    // Query the two inner pages
    let result = query_range(exec_page, pz * 2)?.collect::<Result<Vec<_>>>()?;

    // On some OSs the pages are merged into one region
    assert!(matches!(result.len(), 1 | 2));
    assert_eq!(result.iter().map(Region::len).sum::<usize>(), pz * 2);
    assert_eq!(result[0].protection(), Protection::NONE);
    Ok(())
  }

  #[test]
  fn protect_has_inclusive_lower_and_exclusive_upper_bound() -> Result<()> {
    let map = alloc_pages(&[
      Protection::READ_WRITE,
      Protection::READ,
      Protection::READ_WRITE,
      Protection::READ,
    ]);

    // Alter the protection of the second page
    let second_page = unsafe { map.as_ptr().add(page::size()) };
    unsafe {
      let second_page_end = second_page.offset(page::size() as isize - 1);
      protect(second_page_end, 1, Protection::NONE)?;
    }

    let regions = query_range(map.as_ptr(), page::size() * 3)?.collect::<Result<Vec<_>>>()?;
    assert_eq!(regions.len(), 3);
    assert_eq!(regions[0].protection(), Protection::READ_WRITE);
    assert_eq!(regions[1].protection(), Protection::NONE);
    assert_eq!(regions[2].protection(), Protection::READ_WRITE);

    // Alter the protection of '2nd_page_start .. 2nd_page_end + 1'
    unsafe {
      protect(second_page, page::size() + 1, Protection::READ_EXECUTE)?;
    }

    let regions = query_range(map.as_ptr(), page::size() * 3)?.collect::<Result<Vec<_>>>()?;
    assert!(regions.len() >= 2);
    assert_eq!(regions[0].protection(), Protection::READ_WRITE);
    assert_eq!(regions[1].protection(), Protection::READ_EXECUTE);
    assert!(regions[1].len() >= page::size());

    Ok(())
  }

  #[test]
  fn protect_with_handle_resets_protection() -> Result<()> {
    let map = alloc_pages(&[Protection::READ]);

    unsafe {
      let _handle = protect_with_handle(map.as_ptr(), page::size(), Protection::READ_WRITE)?;
      assert_eq!(query(map.as_ptr())?.protection(), Protection::READ_WRITE);
    };

    assert_eq!(query(map.as_ptr())?.protection(), Protection::READ);
    Ok(())
  }

  #[test]
  fn protect_with_handle_only_alters_protection_of_affected_pages() -> Result<()> {
    let pages = [
      Protection::READ_WRITE,
      Protection::READ,
      Protection::READ_WRITE,
      Protection::READ_EXECUTE,
      Protection::NONE,
    ];
    let map = alloc_pages(&pages);

    let second_page = unsafe { map.as_ptr().add(page::size()) };
    let region_size = page::size() * 3;

    unsafe {
      let _handle = protect_with_handle(second_page, region_size, Protection::NONE)?;
      let region = query(second_page)?;

      assert_eq!(region.protection(), Protection::NONE);
      // Some platforms may merge adjacent identically protected pages, so the
      // returned region base can precede `second_page` as long as it contains it.
      assert!(region.as_range().contains(&second_page.addr()));
    }

    let regions =
      query_range(map.as_ptr(), page::size() * pages.len())?.collect::<Result<Vec<_>>>()?;

    // Region descriptors may be merged or split depending on the OS query
    // backend; compare by page rather than assuming a 1:1 region count/base.
    assert!(!regions.is_empty());
    for (index, expected) in pages.iter().enumerate() {
      let address = unsafe { map.as_ptr().add(page::size() * index) };
      let region = regions
        .iter()
        .find(|region| region.as_range().contains(&address.addr()))
        .expect("expected region covering page");
      assert_eq!(region.protection(), *expected);
    }

    Ok(())
  }

  #[test]
  fn clamp_regions_limits_outer_and_removes_empty_regions() {
    let region = |range: Range<usize>, protection| Region {
      base: ptr::without_provenance(range.start),
      size: range.len(),
      protection,
      ..Region::default()
    };
    let mut regions = alloc::vec![
      region(0x1000..0x4000, Protection::READ_WRITE),
      region(0x4000..0x4000, Protection::NONE),
      region(0x5000..0x9000, Protection::READ),
    ];

    clamp_regions(&mut regions, 0x3000..0x7000);

    let result = regions
      .iter()
      .map(|region| (region.as_range(), region.protection()))
      .collect::<Vec<_>>();
    assert_eq!(
      result,
      [
        (0x3000..0x4000, Protection::READ_WRITE),
        (0x5000..0x7000, Protection::READ),
      ]
    );
  }

  #[test]
  fn protect_rejects_range_exceeding_address_space() -> Result<()> {
    let map = alloc_pages(&[Protection::READ]);
    let address = unsafe { map.as_ptr().add(1) };

    assert!(matches!(
      unsafe { protect(address, usize::MAX, Protection::READ_WRITE) },
      Err(Error::InvalidParameter("size"))
    ));
    assert!(matches!(
      unsafe { protect_with_handle(address, usize::MAX, Protection::READ_WRITE) },
      Err(Error::InvalidParameter("size"))
    ));

    assert_eq!(query(address)?.protection(), Protection::READ);
    Ok(())
  }

  #[test]
  fn protect_with_handle_restores_every_subrange() -> Result<()> {
    let pz = page::size();
    // Adjacent pages share protection, so ranges can start & end mid-region
    let pages = [
      Protection::READ_WRITE,
      Protection::READ_WRITE,
      Protection::READ_WRITE,
      Protection::READ,
      Protection::READ,
      Protection::NONE,
    ];
    let map = crate::alloc(pz * pages.len(), Protection::READ_WRITE)?;
    let base = map.as_ptr::<u8>();

    for start in 0..pages.len() {
      for end in start + 1..=pages.len() {
        unsafe {
          for (index, protection) in pages.iter().enumerate() {
            protect(base.add(pz * index), pz, *protection)?;
          }

          let size = pz * (end - start);
          let handle = protect_with_handle(base.add(pz * start), size, Protection::READ_EXECUTE)?;

          for (index, original) in pages.iter().enumerate() {
            let expected = if (start..end).contains(&index) {
              Protection::READ_EXECUTE
            } else {
              *original
            };
            let actual = query(base.add(pz * index))?.protection();
            assert_eq!(actual, expected, "held: page {index}, range {start}..{end}");
          }

          drop(handle);

          for (index, expected) in pages.iter().enumerate() {
            let actual = query(base.add(pz * index))?.protection();
            assert_eq!(actual, *expected, "page {index}, range {start}..{end}");
          }
        }
      }
    }
    Ok(())
  }
}
