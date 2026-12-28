//! Registers and atomic sets.

use std::sync::atomic::Ordering::Relaxed;

use itsybitsy::{AtomicBitSet, Register, bitset};

#[test]
fn registers_are_const() {
    const VALUE: u16 = Register::<u16>::new(0xFFFF).with::<4, 8>(0x12).get();
    assert_eq!(VALUE, 0xF12F);
    assert_eq!(Register::<u16>::new(VALUE).read::<4, 8>(), 0x12);
    assert_eq!(Register::<u64>::new(u64::MAX).read::<0, 64>(), u64::MAX);
    assert_eq!(Register::<u128>::new(1 << 127).read::<127, 1>(), 1);
}

#[test]
#[should_panic(expected = "does not fit in the field")]
fn oversized_values_are_rejected() {
    Register::<u8>::new(0).write::<2, 3>(8);
}

#[test]
fn threads_claim_each_member_once() {
    let set = <AtomicBitSet![100]>::new();
    let claims: usize = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..4)
            .map(|_| scope.spawn(|| (0..100).filter(|&index| set.insert(index, Relaxed)).count()))
            .collect();

        workers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .sum()
    });

    assert_eq!(claims, 100);
    assert!(set.remove(7, Relaxed) && !set.remove(7, Relaxed));
    assert!(set.toggle(7, Relaxed) && !set.toggle(8, Relaxed));
    assert!(!set.contains(8, Relaxed) && !set.contains(100, Relaxed));
    assert_eq!(set.load(Relaxed).count_ones(), 99);

    set.store(&bitset![100; 5], Relaxed);
    assert_eq!(set.into_inner(), bitset![100; 5]);
    assert!(AtomicBitSet::from(bitset![100; 5]).contains(5, Relaxed));
}
