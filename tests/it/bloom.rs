//! Bloom filters: no false negatives, the promised rate of false positives, safe unions.

use std::hash::{BuildHasherDefault, DefaultHasher, Hasher};

use itsybitsy::{BloomFilter, CountingBloomFilter, prelude::*};
use proptest::prelude::*;

/// A good hash function with a fixed seed, so that the rates are the same in each run.
type Fixed = BuildHasherDefault<DefaultHasher>;

/// Returns integers as they are, like the fast hashers for integer keys.
#[derive(Default)]
struct Identity(u64);

impl Hasher for Identity {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, _: &[u8]) {
        unreachable!("the tests hash u64 only");
    }

    fn write_u64(&mut self, value: u64) {
        self.0 = value;
    }
}

/// Fills a filter with `0..items` and returns the share of false positives behind them.
fn measured_rate<S: std::hash::BuildHasher + Default>(items: usize, rate: f64) -> f64 {
    let mut filter = BloomFilter::with_hasher(items, rate, S::default());
    let items = items as u64;
    filter.extend(0..items);
    assert!((0..items).all(|value| filter.may_contain(&value)));
    let queries = 200_000_u32;
    let wrong = (items..items + u64::from(queries)).filter(|value| filter.may_contain(value));

    f64::from(u32::try_from(wrong.count()).unwrap()) / f64::from(queries)
}

#[test]
#[cfg_attr(miri, ignore = "too slow")]
fn false_positives_stay_near_the_requested_rate() {
    for (items, rate) in [(100, 0.1), (10_000, 0.01), (10_000, 0.5), (50_000, 0.001)] {
        let good = measured_rate::<Fixed>(items, rate);
        let weak = measured_rate::<BuildHasherDefault<Identity>>(items, rate);
        assert!(good < rate * 1.25, "{good} for {rate}");
        assert!(weak < rate * 1.25, "{weak} for {rate} with a weak hash");
    }
}

#[test]
fn overfull_filters_still_find_all_values() {
    let mut filter = BloomFilter::with_hasher(20, 0.01, Fixed::default());
    filter.extend(0..200_u64);
    assert!((0..200_u64).all(|value| filter.may_contain(&value)));
}

#[test]
fn size_follows_items_and_rate() {
    let filter = BloomFilter::with_hasher(1000, 0.01, Fixed::default());
    assert_eq!((filter.probes(), filter.bits().capacity()), (7, 10_100));
    let smallest = BloomFilter::with_hasher(0, 0.9, Fixed::default());
    assert_eq!((smallest.probes(), smallest.bits().capacity()), (1, 2));
}

#[test]
fn insert_reports_new_values_and_clear_forgets_them() {
    let mut filter = BloomFilter::with_hasher(10, 0.01, Fixed::default());
    assert!(filter.is_empty() && !filter.may_contain("a"));
    assert!(filter.insert("a"));
    assert!(!filter.insert("a"));
    assert!(filter.may_contain("a") && filter.bits().any());
    filter.clear();
    assert!(filter.is_empty() && !filter.may_contain("a"));
}

proptest! {
    #[test]
    fn unions_contain_both_sides(a: Vec<u32>, b: Vec<u32>) {
        let mut left = BloomFilter::with_hasher(100, 0.01, Fixed::default());
        let mut right = left.clone();
        let mut both = left.clone();
        left.extend(&a);
        right.extend(&b);
        both.extend(a.iter().chain(&b));
        left.union_with(&right);
        prop_assert_eq!(left.bits(), both.bits());
        prop_assert!(a.iter().chain(&b).all(|value| left.may_contain(value)));
    }
}

#[test]
#[cfg(feature = "std")]
fn clones_of_a_random_filter_can_be_merged() {
    let mut left = BloomFilter::new(10, 0.01);
    let mut right = left.clone();
    right.insert(&1);
    left.union_with(&right);
    assert!(left.may_contain(&1));
}

#[test]
#[cfg(feature = "std")]
#[should_panic(expected = "different hash functions")]
fn differently_seeded_filters_cannot_be_merged() {
    BloomFilter::new(10, 0.01).union_with(&BloomFilter::new(10, 0.01));
}

#[test]
#[should_panic(expected = "different sizes")]
fn differently_sized_filters_cannot_be_merged() {
    let small = BloomFilter::with_hasher(10, 0.01, Fixed::default());
    BloomFilter::with_hasher(11, 0.01, Fixed::default()).union_with(&small);
}

#[test]
fn impossible_requests_panic() {
    for (items, rate) in [
        (1, 0.0),
        (1, 1.0),
        (1, f64::NAN),
        (1, f64::INFINITY),
        (usize::MAX, 0.1),
    ] {
        let create = || BloomFilter::with_hasher(items, rate, Fixed::default());
        assert!(std::panic::catch_unwind(create).is_err());
    }
}

proptest! {
    #[test]
    fn removal_keeps_all_other_values(values: Vec<u16>, removed in prop::collection::vec(any::<bool>(), 100)) {
        // Too small on purpose, so that values share counters.
        let mut filter = CountingBloomFilter::with_hasher(10, 0.1, Fixed::default());
        filter.extend(&values);
        let mut kept = Vec::new();

        for (value, &remove) in values.iter().zip(removed.iter().cycle()) {
            if remove {
                prop_assert!(filter.remove(value));
            } else {
                kept.push(value);
            }
        }

        prop_assert!(kept.iter().all(|value| filter.may_contain(value)));
    }

    #[test]
    fn both_filters_agree_until_a_removal(values: Vec<u16>, queries: Vec<u16>) {
        let mut plain = BloomFilter::with_hasher(20, 0.1, Fixed::default());
        let mut counting = CountingBloomFilter::with_hasher(20, 0.1, Fixed::default());

        for value in &values {
            prop_assert_eq!(plain.insert(value), counting.insert(value));
        }

        for value in values.iter().chain(&queries) {
            prop_assert_eq!(plain.may_contain(value), counting.may_contain(value));
        }
    }
}

#[test]
fn removing_everything_empties_the_filter() {
    let mut filter = CountingBloomFilter::with_hasher(100, 0.01, Fixed::default());
    filter.extend(0..100_u32);
    assert!((0..100_u32).all(|value| filter.remove(&value)));
    assert!(filter.is_empty());
    assert!(!filter.remove(&1_u32));
    assert!(filter.is_empty());
}

#[test]
fn repeated_values_are_counted() {
    let mut filter = CountingBloomFilter::with_hasher(100, 0.01, Fixed::default());
    assert!(filter.insert("a") && !filter.insert("a"));
    assert!(filter.remove("a") && filter.may_contain("a"));
    assert!(filter.remove("a") && !filter.may_contain("a"));
}

#[test]
fn full_counters_never_lose_a_value() {
    let mut filter = CountingBloomFilter::with_hasher(100, 0.01, Fixed::default());

    for _ in 0..20 {
        filter.insert("a");
    }

    for _ in 0..20 {
        assert!(filter.remove("a"));
    }

    assert!(filter.may_contain("a"));
    filter.clear();
    assert!(filter.is_empty() && !filter.may_contain("a"));
}

#[test]
fn removing_unknown_values_does_not_underflow() {
    // Two probes in three counters: many values hit the same counter twice.
    let mut mistaken = 0;

    for value in 1..100_u32 {
        let mut filter = CountingBloomFilter::with_hasher(1, 0.3, Fixed::default());
        filter.insert(&0_u32);
        let before = format!("{filter:?}");

        if filter.remove(&value) {
            mistaken += 1;
            assert!(!filter.may_contain(&value));
        } else {
            assert_eq!(format!("{filter:?}"), before);
        }
    }

    assert!((1..99).contains(&mistaken), "both outcomes occur");
}

#[test]
#[cfg(feature = "std")]
fn randomly_seeded_counting_filters_work() {
    let mut filter = CountingBloomFilter::new(10, 0.01);
    assert_eq!(filter.probes(), 7);
    assert!(filter.insert(&1) && filter.remove(&1) && filter.is_empty());
}
