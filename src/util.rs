use crate::{Error, Result, page};

/// Validates & rounds an address-size pair to their respective page boundary.
///
/// Fails if the size is zero, or if the range exceeds the address space.
pub fn round_to_page_boundaries<T>(address: *const T, size: usize) -> Result<(*const T, usize)> {
  if size == 0 {
    return Err(Error::InvalidParameter("size"));
  }

  let base = page::floor(address);
  let size = (address.addr() - base.addr())
    .checked_add(size)
    .and_then(|size| size.checked_next_multiple_of(page::size()))
    // The range may include the last page, so check its last byte, not its end
    .filter(|size| base.addr().checked_add(size - 1).is_some())
    .ok_or(Error::InvalidParameter("size"))?;

  Ok((base, size))
}

#[cfg(test)]
mod tests {
  use super::*;
  use core::ptr;

  #[test]
  fn round_to_page_boundaries_works() -> Result<()> {
    let pz = page::size();
    let values = &[
      ((1, pz), (0, pz * 2)),
      ((0, pz - 1), (0, pz)),
      ((0, pz + 1), (0, pz * 2)),
      ((pz - 1, 1), (0, pz)),
      ((pz + 1, pz), (pz, pz * 2)),
      ((pz, pz), (pz, pz)),
    ];

    for ((before_address, before_size), (after_address, after_size)) in values {
      let (address, size) = round_to_page_boundaries(
        ptr::with_exposed_provenance::<()>(*before_address),
        *before_size,
      )?;
      assert_eq!(
        (address, size),
        (
          ptr::with_exposed_provenance::<()>(*after_address),
          *after_size
        )
      );
    }
    Ok(())
  }

  #[test]
  fn round_to_page_boundaries_accepts_last_page() -> Result<()> {
    let pz = page::size();
    let last_page = usize::MAX - pz + 1;

    for (before, after) in [
      ((usize::MAX, 1), (last_page, pz)),
      ((last_page, pz), (last_page, pz)),
      ((pz, last_page), (pz, last_page)),
      ((pz + 1, last_page - 1), (pz, last_page)),
      ((0, last_page), (0, last_page)),
    ] {
      let (address, size) =
        round_to_page_boundaries(ptr::without_provenance::<()>(before.0), before.1)?;
      assert_eq!((address.addr(), size), after);
    }
    Ok(())
  }

  #[test]
  fn round_to_page_boundaries_rejects_range_exceeding_address_space() {
    let pz = page::size();
    let last_page = usize::MAX - pz + 1;

    for (address, size) in [
      (0, usize::MAX),
      (0, last_page + 1),
      (1, usize::MAX),
      (1, last_page),
      (pz - 1, usize::MAX),
      (pz, usize::MAX),
      (pz, last_page + 1),
      (pz + 1, last_page),
      (last_page, pz + 1),
      (usize::MAX, 2),
      (usize::MAX, usize::MAX),
    ] {
      assert!(
        matches!(
          round_to_page_boundaries(ptr::without_provenance::<()>(address), size),
          Err(Error::InvalidParameter("size"))
        ),
        "address: {address:#x}, size: {size:#x}"
      );
    }
  }
}
