# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.0](https://github.com/sunsided/itsybitsy/compare/v0.1.0...v0.2.0) - 2026-12-28

### Added

- Add CountingBloomFilter

### Changed

- Test iterator lengths on views with ones behind their end
- Count the ones of an iterator only on request
- Update the measurements in the README
- Make the range check of the iterators cheaper
- Avoid redundant work for zeros and sparse conversions
- Document empty grids with huge extents
- Evaluate apply_delta in blocks
- Keep iterators in range when cell views change
- Restrict apply_delta to types that own their bits
- Check both outcomes of removing an unknown value

## [0.1.0](https://github.com/sunsided/itsybitsy/releases/tag/v0.1.0) - 2026-12-28

### Added

- Add BitVec::grow_and_set
- Add BloomFilter
- Add README sections, review rules, hooks and contributing guide
- Add REUSE licensing with CC0 examples
- Add BitSlice references behind the bitslice feature
- Add grids, sparse sets, interchange format, rayon and serde
- Add rank/select indexes, registers and atomic sets
- Add dense core, lazy expressions and views
- Add project scaffold

### Changed

- Update the README for the crates.io release
- Document the union check and test overfull Bloom filters
- Test that malformed runs are rejected
- Extend the Taskfile and CI checks

### Security

- Harden the decoder of untrusted bytes
