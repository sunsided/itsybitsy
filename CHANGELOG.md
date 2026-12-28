# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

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
