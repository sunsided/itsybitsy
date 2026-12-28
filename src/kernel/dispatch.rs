//! Picks the instruction set a kernel runs with.
//!
//! This is one of the two modules that use unsafe code: calling a `#[target_feature]`
//! function is only sound on a CPU that has the feature.

use super::Kernel;

/// Runs `kernel` with the best instruction set for a workload of `bits` bits.
#[cfg(not(all(feature = "std", target_arch = "x86_64", not(miri))))]
#[inline]
pub(super) fn run<K: Kernel>(_bits: usize, kernel: K) -> K::Output {
    kernel.run()
}

#[cfg(all(feature = "std", target_arch = "x86_64", not(miri)))]
pub(super) use x86::run;

/// Runtime dispatch on `x86_64`, whose baseline has neither AVX nor a popcount instruction.
#[cfg(all(feature = "std", target_arch = "x86_64", not(miri)))]
mod x86 {
    use super::Kernel;
    use crate::word::BLOCK_BITS;

    /// Workloads below this size run inline: the call would cost more than it saves.
    const DISPATCH_BITS: usize = 2 * BLOCK_BITS;

    /// Runs `kernel` with the best instruction set for a workload of `bits` bits.
    #[inline]
    pub(in crate::kernel) fn run<K: Kernel>(bits: usize, kernel: K) -> K::Output {
        if bits < DISPATCH_BITS {
            return kernel.run();
        }

        run_detected(kernel)
    }

    /// Runs `kernel` with the widest instruction set this CPU supports.
    #[expect(
        unsafe_code,
        reason = "calls functions compiled for detected CPU features"
    )]
    fn run_detected<K: Kernel>(kernel: K) -> K::Output {
        if has_avx512() {
            // SAFETY: `has_avx512` checked every feature that `run_avx512` enables.
            return unsafe { run_avx512(kernel) };
        }

        if has_avx2() {
            // SAFETY: `has_avx2` checked every feature that `run_avx2` enables.
            return unsafe { run_avx2(kernel) };
        }

        kernel.run()
    }

    /// Reports whether the CPU has all features of [`run_avx2`].
    #[inline]
    fn has_avx2() -> bool {
        is_x86_feature_detected!("avx2")
            && is_x86_feature_detected!("bmi1")
            && is_x86_feature_detected!("popcnt")
    }

    /// Reports whether the CPU has all features of [`run_avx512`].
    #[inline]
    fn has_avx512() -> bool {
        is_x86_feature_detected!("avx512f")
            && is_x86_feature_detected!("avx512vl")
            && is_x86_feature_detected!("avx512vpopcntdq")
            && has_avx2()
    }

    /// Compiles `kernel` for AVX2.
    #[target_feature(enable = "avx2,bmi1,popcnt")]
    fn run_avx2<K: Kernel>(kernel: K) -> K::Output {
        kernel.run()
    }

    /// Compiles `kernel` for AVX-512 with vector population count.
    #[target_feature(enable = "avx512f,avx512vl,avx512vpopcntdq,avx2,bmi1,popcnt")]
    fn run_avx512<K: Kernel>(kernel: K) -> K::Output {
        kernel.run()
    }

    /// Compares every instruction set this CPU supports with the baseline.
    #[cfg(all(test, feature = "alloc"))]
    mod tests {
        use super::{has_avx2, has_avx512, run_avx2, run_avx512};
        use crate::kernel::{AnyOne, CountOnes, Kernel};
        use crate::{BitOps, BitVec};

        /// Bits that differ from word to word, a few of them set.
        fn sample(len: usize) -> BitVec {
            (0..len).map(|index| index * index % 11 == 3).collect()
        }

        /// Runs `kernel` through each supported path and checks the results.
        #[expect(
            unsafe_code,
            reason = "calls functions compiled for detected CPU features"
        )]
        fn check<K: Kernel + Clone>(kernel: &K)
        where
            K::Output: PartialEq + core::fmt::Debug,
        {
            let expected = kernel.clone().run();

            if has_avx2() {
                // SAFETY: the features were detected.
                assert_eq!(unsafe { run_avx2(kernel.clone()) }, expected);
            }

            if has_avx512() {
                // SAFETY: the features were detected.
                assert_eq!(unsafe { run_avx512(kernel.clone()) }, expected);
            }
        }

        #[test]
        fn instruction_sets_agree() {
            for len in [0, 1, 63, 511, 512, 513, 1024, 5000] {
                let bits = sample(len);
                let other = BitVec::repeat(true, len);
                check(&CountOnes(&bits));
                check(&CountOnes((&bits & &other) ^ !&bits));
                check(&AnyOne(&bits));
                check(&AnyOne(&bits & !&other));
                assert_eq!(
                    bits.count_ones(),
                    bits.iter_bits().filter(|&bit| bit).count()
                );
            }
        }
    }
}
