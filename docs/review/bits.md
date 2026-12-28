---
title: Bit storage and kernels
applyTo: "src/**,tests/it/**,benches/**"
summary: Tail bits, word sizes, length checks, inlined accessors, dispatch and the reference tests.
---

# Bit storage and kernels

- Owned types keep the unused bits of the last word at zero. `Eq` and `Hash` compare words, so
  each write to storage must keep this invariant. A `BitSource` can return dirty tail bits. The
  code that consumes the words masks them.
- Code does not assume 64-bit words. It uses `WORD_BITS`, `words_for` and the masks from
  `src/word.rs`. `task test:word32` tests the 32-bit form.
- An operation on two sequences panics if the lengths are different. The check runs one time
  for each operation, not for each word. The docs have a `# Panics` section.
- `BitSource::word` and `BitSource::block` are `#[inline(always)]` in each implementation. If
  not, the AVX2 kernels call baseline code and lose their speed.
- SIMD kernels go through `src/kernel/dispatch.rs`. A test compares each path with the
  portable code. The AVX-512 path ran only if the CI log shows `avx512f`,
  `avx512vl` and `avx512_vpopcntdq`.
- A new operation has a property test against a naive reference or another crate. The test
  includes lengths around word and block limits.
- Proptest regressions are committed. A bug that a fuzzer finds becomes a normal test.
- A performance claim in a change has a benchmark result from `task bench`.
