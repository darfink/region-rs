# Changelog

All notable changes to this project will be documented in this file.

## [Unreleased]

## [4.1.2] - 2026-12-28

### Changed

- Widened the `windows-sys` requirement to `>=0.52, <0.102`, allowing dependents to
  share a single `windows-sys` version with 0.101 (thanks
  [@xtqqczze](https://github.com/xtqqczze); #44).

## [4.1.1] - 2026-12-26

### Fixed

- Fixed an ambiguous documentation link on `alloc_at`, which caused the docs.rs
  build of 4.1.0 to fail.

## [4.1.0] - 2026-12-25

### Fixed

- `alloc_at` no longer replaces existing mappings on Unix. It now returns an
  error if the range is in use, as it does on Windows (#46).
- `alloc_at` can now allocate writable and executable memory on macOS on Apple
  Silicon.

## [4.0.3] - 2026-12-25

### Fixed

- Dropping a `ProtectGuard` no longer changes the protection of pages past the
  range, when the range starts inside a region and spans several (#45).
- Queries on OpenBSD no longer end early if another thread splits a region, which
  could cause mapped memory to be reported as unmapped.
- A range that exceeds the address space no longer overflows, which caused a panic
  in debug builds, and only part of the range to be used in release builds.
  `query_range` clamps the range, while `protect`, `protect_with_handle`, `lock`,
  `unlock` and `alloc_at` return `Error::InvalidParameter`.
- `Protection::READ` and `Protection::EXECUTE` are no longer swapped on GNU/Hurd
  and Redox.
- `Error::SystemCall` now contains the actual error code on Redox, instead of 0.

## [4.0.2] - 2026-11-19

### Changed

- Polished README and rustdoc copy across the crate, fixing typos, duplicated doc lines on `Protection::from_bits_unchecked`, and inaccurate fault/compatibility wording.
- Fixed the `std::io::Error::other` documentation link on `Error::into_io_error`.

## [4.0.1] - 2026-09-23

### Changed

- Widened the `mach2` requirement from 0.4 to `>=0.4.2, <0.8` (macOS & iOS),
  allowing dependents to share a single `mach2` version.
- Depend on `libc` & `mach2` without their default (`std`) features.

### Fixed

- Resolved Clippy `ptr_as_ptr` violations on FreeBSD, NetBSD & Windows.

## [4.0.0] - 2026-08-07

### Added

- Added an explicit MSRV of Rust 1.85.
- Added `#![no_std]` support with an optional `std` feature (enabled by
  default). The crate always uses `core`/`alloc` instead of assuming the
  standard library.
- Added GNU/Hurd support via the Linux `/proc/self/maps` query backend. CI compile-checks Hurd with nightly `-Zbuild-std=core,alloc` because prebuilt `rust-std` is unavailable via rustup.
- Added Redox OS support for allocation / protection / locking. Region querying
  is not available there yet and returns `Error::UnmappedRegion`.
- Added `Region::max_protection()`.
- Added `Allocation::is_empty()`.
- Under the `std` feature, `Error::SystemCall` displays via `std::io::Error`
  and converts with `From<Error> for std::io::Error` /
  `Error::into_os_error()`.
- Added a Windows-only regression covering large `Protection::NONE` address-space
  reservations.

### Changed
- OpenBSD now uses `libc::kinfo_vmentry` / `KVE_*` instead of a local copy (thanks [@devnexen](https://github.com/devnexen); closes #20).

- Bumped the crate edition from 2018 to 2024.
- Upgraded `bitflags` to 2.x.
- Widened the Windows dependency to `windows-sys = ">=0.52, <=0.61"`.
- Updated `libc` and retained `mach2`.
- Adopted strict-provenance pointer helpers throughout the crate.
- Made `unlock` `unsafe`.
- Changed `Error::SystemCall` to carry a raw OS error code (`i32`) instead of
  `std::io::Error`, so system-call failures remain representable without `std`.
  With `std` enabled, display/conversion still go through `io::Error`.
- On Windows, `alloc(..., Protection::NONE)` now reserves address space without
  committing pages.
- Modernized GitHub Actions workflows:
  - bumped `actions/checkout` to v6 and migrated BSD jobs to CPA custom shell (`cpa.sh`)
  - added Hurd compile coverage via nightly `-Zbuild-std=core,alloc`
  - moved Android to compile-check coverage while cross linking is broken
  - replaced unmaintained `actions-rs/*` usage
  - updated checkout / toolchain / Pages deploy actions
  - added an explicit MSRV CI job
  - refreshed runner / BSD matrix versions

### Removed

- Dropped the ancient MIPS CI target that required a pinned Rust 1.52 toolchain.

### Fixed

- Fixed Clippy / documentation lint noise that blocked modern toolchains.
- Fixed Windows system-info caching to avoid `static mut` on recent Rust.

## [3.0.2] - 2024-03-25

### Removed

- Removed explicit support for OpenBSD < 7.x (req libc locking)

### Fixed

- Dropped explicit versioning of `libc` version.

## [3.0.1] - 2024-03-06

### Added

- Added support for NetBSD.
- Added support for non-standard UNIX flags w/ `Protection::from_bits_*`.

### Changed

- Replaced deprecated `winapi` with `windows-sys`.
- Replaced deprecated `mach` with `mach2`.

### Fixed

- Fixed `query` to recursively query pages on macOS.
- Fixed `MAP_JIT` to be set when allocating (R)WX pages on macOS (aarch64).

## [3.0.0] - 2021-08-05

### Added

- Added support for OpenBSD.
- Added support for Illumos.
- Added support for memory allocations (`alloc` & `alloc_at`).
- Added `QueryIter` for lazily iterating regions.
- Added `inline` annotation where applicable.

### Changed

- Addresses are now defined as `*const T` (instead of `*const u8`).
- `Region` state has been internalized, now exposed via methods.
- `Error` enumerations have been altered.
- `query_iter` now returns an iterator.

### Removed

- Removed `page::size_from_range`.
- Removed deprecated functionality.

[unreleased]: https://github.com/darfink/region-rs/compare/v4.1.2...HEAD
[4.1.2]: https://github.com/darfink/region-rs/compare/v4.1.1...v4.1.2
[4.1.1]: https://github.com/darfink/region-rs/compare/v4.1.0...v4.1.1
[4.1.0]: https://github.com/darfink/region-rs/compare/v4.0.3...v4.1.0
[4.0.3]: https://github.com/darfink/region-rs/compare/v4.0.2...v4.0.3
[4.0.2]: https://github.com/darfink/region-rs/compare/v4.0.1...v4.0.2
[4.0.1]: https://github.com/darfink/region-rs/compare/v4.0.0...v4.0.1
[4.0.0]: https://github.com/darfink/region-rs/compare/v3.0.2...v4.0.0
[3.0.2]: https://github.com/darfink/region-rs/compare/v3.0.1...v3.0.2
[3.0.1]: https://github.com/darfink/region-rs/compare/v3.0.0...v3.0.1
[3.0.0]: https://github.com/darfink/region-rs/compare/v2.2.0...v3.0.0
