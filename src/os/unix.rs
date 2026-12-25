use crate::{Error, Protection, Result};
use libc::{MAP_ANON, MAP_FAILED, MAP_PRIVATE};
use libc::{PROT_EXEC, PROT_NONE, PROT_READ, PROT_WRITE};

/// Flags for mapping memory at a specific address.
///
/// `MAP_FIXED` on its own must never be used, since it replaces any existing
/// mappings. None of these flags do.
///
/// Without any flag the address is a hint, which most kernels follow if the
/// range is free. The others need a flag: FreeBSD & NetBSD ignore hints close to
/// the data segment, Linux ignores them close to a stack, and Redox ignores them
/// entirely. Linux before 4.17 does not know its flag, and treats the address as
/// a hint.
const MAP_AT_ADDRESS: libc::c_int = {
  #[cfg(target_os = "linux")]
  {
    libc::MAP_FIXED_NOREPLACE
  }
  #[cfg(target_os = "android")]
  {
    // `MAP_FIXED_NOREPLACE`, which `libc` does not define for Android
    0x100000
  }
  #[cfg(target_os = "freebsd")]
  {
    libc::MAP_FIXED | libc::MAP_EXCL
  }
  #[cfg(target_os = "netbsd")]
  {
    libc::MAP_TRYFIXED
  }
  #[cfg(target_os = "redox")]
  {
    // `MAP_FIXED_NOREPLACE`, which older versions of `libc` do not define
    0x000C
  }
  #[cfg(not(any(
    target_os = "linux",
    target_os = "android",
    target_os = "freebsd",
    target_os = "netbsd",
    target_os = "redox"
  )))]
  {
    0
  }
};

pub fn page_size() -> usize {
  unsafe { libc::sysconf(libc::_SC_PAGESIZE) as usize }
}

pub unsafe fn alloc(base: *const (), size: usize, protection: Protection) -> Result<*const ()> {
  let mut native_prot = protection.to_native();

  // This adjustment ensures that the behavior of memory allocation is
  // orthogonal across all platforms by aligning NetBSD's protection flags and
  // PaX behavior with those of other operating systems.
  if cfg!(target_os = "netbsd") {
    let max_protection = (PROT_READ | PROT_WRITE | PROT_EXEC) << 3;
    native_prot |= max_protection;
  }

  let mut flags = MAP_PRIVATE | MAP_ANON;

  if !base.is_null() {
    flags |= MAP_AT_ADDRESS;
  }

  #[cfg(all(target_vendor = "apple", target_arch = "aarch64"))]
  if matches!(
    protection,
    Protection::WRITE_EXECUTE | Protection::READ_WRITE_EXECUTE
  ) {
    // Under macOS Hardened Runtime on arm64, MAP_JIT is required for writable + executable regions.
    flags |= libc::MAP_JIT;
  }

  match unsafe { libc::mmap(base.cast_mut().cast(), size, native_prot, flags, -1, 0) } {
    MAP_FAILED => Err(Error::last_os_error()),
    // The kernel picks another address if it cannot use the requested one
    address if !base.is_null() && address.addr() != base.addr() => {
      unsafe { free(address.cast(), size)? };
      Err(Error::SystemCall(libc::EEXIST))
    }
    address => Ok(address.cast()),
  }
}

pub unsafe fn free(base: *const (), size: usize) -> Result<()> {
  match unsafe { libc::munmap(base.cast_mut().cast(), size) } {
    0 => Ok(()),
    _ => Err(Error::last_os_error()),
  }
}

pub unsafe fn protect(base: *const (), size: usize, protection: Protection) -> Result<()> {
  match unsafe { libc::mprotect(base.cast_mut().cast(), size, protection.to_native()) } {
    0 => Ok(()),
    _ => Err(Error::last_os_error()),
  }
}

pub fn lock(base: *const (), size: usize) -> Result<()> {
  match unsafe { libc::mlock(base.cast(), size) } {
    0 => Ok(()),
    _ => Err(Error::last_os_error()),
  }
}

pub fn unlock(base: *const (), size: usize) -> Result<()> {
  match unsafe { libc::munlock(base.cast(), size) } {
    0 => Ok(()),
    _ => Err(Error::last_os_error()),
  }
}

impl Protection {
  const fn to_native(self) -> libc::c_int {
    // Any other flags are already native. This allows users to include
    // non-standard flags with `Protection::from_bits_retain`.
    let mut native = self.difference(Protection::READ_WRITE_EXECUTE).bits() as libc::c_int;

    if self.contains(Protection::READ) {
      native |= PROT_READ;
    }
    if self.contains(Protection::WRITE) {
      native |= PROT_WRITE;
    }
    if self.contains(Protection::EXECUTE) {
      native |= PROT_EXEC;
    }

    native
  }
}

// The native values differ between platforms (e.g. `PROT_READ` is 4 on Hurd &
// Redox). Check them at compile time, since CI cannot run tests on all platforms.
const _: () = {
  assert!(Protection::NONE.to_native() == PROT_NONE);
  assert!(Protection::READ.to_native() == PROT_READ);
  assert!(Protection::WRITE.to_native() == PROT_WRITE);
  assert!(Protection::EXECUTE.to_native() == PROT_EXEC);
};

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn non_standard_protection_flags_are_retained() {
    let flag = 1 << 4;
    let protection = Protection::READ_EXECUTE | Protection::from_bits_retain(flag);

    assert_eq!(
      protection.to_native(),
      PROT_READ | PROT_EXEC | flag as libc::c_int
    );
  }

  #[test]
  fn protection_flags_are_mapped_to_native() {
    let rwx = PROT_READ | PROT_WRITE | PROT_EXEC;

    assert_eq!(Protection::NONE.to_native(), 0);
    assert_eq!(Protection::READ.to_native(), PROT_READ);
    assert_eq!(Protection::READ_WRITE.to_native(), PROT_READ | PROT_WRITE);
    assert_eq!(Protection::READ_WRITE_EXECUTE.to_native(), rwx);
  }
}
