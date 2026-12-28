//! Breadth-first search over STRIPS-style states: a robot fetches a key and opens a door.

use std::collections::{HashSet, VecDeque};

use itsybitsy::{BitSet, bitset, prelude::*};

/// A set of facts; the planning problem has fewer than 64.
type Facts = BitSet![64];

/// The robot is in the hall. The other facts follow the same pattern.
const IN_HALL: usize = 0;
/// The robot is in the study.
const IN_STUDY: usize = 1;
/// The robot is outside.
const OUTSIDE: usize = 2;
/// The robot carries the key.
const HAS_KEY: usize = 3;
/// The front door is locked.
const LOCKED: usize = 4;

/// An action with preconditions and effects.
struct Action {
    /// Shown in the plan.
    name: &'static str,
    /// Facts that must hold.
    requires: Facts,
    /// Facts that must not hold.
    forbids: Facts,
    /// Facts that become true.
    adds: Facts,
    /// Facts that become false.
    deletes: Facts,
}

/// Everything the robot can do.
const ACTIONS: [Action; 5] = [
    Action {
        name: "enter study",
        requires: bitset![64; IN_HALL],
        forbids: bitset![64],
        adds: bitset![64; IN_STUDY],
        deletes: bitset![64; IN_HALL],
    },
    Action {
        name: "return to hall",
        requires: bitset![64; IN_STUDY],
        forbids: bitset![64],
        adds: bitset![64; IN_HALL],
        deletes: bitset![64; IN_STUDY],
    },
    Action {
        name: "take key",
        requires: bitset![64; IN_STUDY],
        forbids: bitset![64; HAS_KEY],
        adds: bitset![64; HAS_KEY],
        deletes: bitset![64],
    },
    Action {
        name: "unlock door",
        requires: bitset![64; IN_HALL, HAS_KEY, LOCKED],
        forbids: bitset![64],
        adds: bitset![64],
        deletes: bitset![64; LOCKED],
    },
    Action {
        name: "leave",
        requires: bitset![64; IN_HALL],
        forbids: bitset![64; LOCKED],
        adds: bitset![64; OUTSIDE],
        deletes: bitset![64; IN_HALL],
    },
];

/// Tests whether `action` can be used in `state`.
fn applicable(state: Facts, action: &Action) -> bool {
    state.contains_all(action.requires) && state.is_disjoint(action.forbids)
}

/// Finds a shortest plan.
fn search(start: Facts, goal: Facts) -> Option<Vec<&'static str>> {
    let mut seen = HashSet::from([start]);
    let mut queue = VecDeque::from([(start, Vec::new())]);

    while let Some((state, plan)) = queue.pop_front() {
        if state.contains_all(goal) {
            return Some(plan);
        }

        for action in ACTIONS.iter().filter(|action| applicable(state, action)) {
            let mut next = state;
            next.apply_effects(action.adds, action.deletes);

            if seen.insert(next) {
                let mut plan = plan.clone();
                plan.push(action.name);
                queue.push_back((next, plan));
            }
        }
    }

    None
}

/// Solves the problem and prints the plan.
fn main() {
    let plan = search(bitset![64; IN_HALL, LOCKED], bitset![64; OUTSIDE]);
    let expected = [
        "enter study",
        "take key",
        "return to hall",
        "unlock door",
        "leave",
    ];

    assert_eq!(plan.as_deref(), Some(&expected[..]));
    println!("{}", expected.join(", "));
}
