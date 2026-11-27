//! The winning first moves a solve lists, and `Limits::try_first`.
//!
//! Listing them stops when the node budget does, so the order they are tried
//! in decides which ones a hard position leaves out. A sweep names the move
//! that was played so it is tried first.

use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard};
use syntaks::board::{set_standard_reserves, Position};
use syntaks::core::SIZE;
use syntaks::takmove::Move;
use syntaks::tinue::{solve_with_tt, Limits, TinueResult, TinueScope, Tt};

static SIZE_LOCK: Mutex<()> = Mutex::new(());

#[must_use]
fn lock_size() -> MutexGuard<'static, ()> {
    SIZE_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn winners(pos: &Position, plies: u32, try_first: &[Move]) -> Vec<Move> {
    let limits = Limits {
        max_plies: plies,
        scope: TinueScope::TakChain,
        try_first,
        ..Default::default()
    };
    match solve_with_tt(pos, &limits, &mut Tt::new(18)).0 {
        TinueResult::Tinue {
            winning_first_moves,
            ..
        } => winning_first_moves,
        other => panic!("expected a tinue, got {other:?}"),
    }
}

/// White completes the bottom row three ways: a flat or the capstone on c1,
/// or the flat on c2 stepping down.
const THREE_WAYS: &str = "2,2,2,2,x/x5/x5/x2,1,x2/1,1,x,1,1 1 5";

#[test]
fn a_move_named_in_try_first_is_listed_right_after_the_primary() {
    let _guard = lock_size();
    SIZE.store(5, Ordering::Release);
    set_standard_reserves(5);
    let parts: Vec<&str> = THREE_WAYS.split_whitespace().collect();
    let pos = Position::from_tps_parts(&parts).unwrap();

    let plain = winners(&pos, 1, &[]);
    assert_eq!(plain.len(), 3, "{plain:?}");
    let last = *plain.last().unwrap();
    let asked = winners(&pos, 1, &[last]);

    assert_eq!(asked[0], plain[0], "the primary is unchanged");
    assert_eq!(asked[1], last, "the named move comes next");
    let mut a = plain.iter().map(|m| m.raw()).collect::<Vec<_>>();
    let mut b = asked.iter().map(|m| m.raw()).collect::<Vec<_>>();
    a.sort_unstable();
    b.sort_unstable();
    assert_eq!(a, b, "the same winners either way");
}

/// A move that is not legal here, or does not win, changes nothing.
#[test]
fn a_move_that_does_not_win_is_ignored() {
    let _guard = lock_size();
    SIZE.store(5, Ordering::Release);
    set_standard_reserves(5);
    let tps = "2,2,x2,1/x,2,2,x2/x2,2,2,1/x4,1/1,1,x,1,x 1 7";
    let parts: Vec<&str> = tps.split_whitespace().collect();
    let pos = Position::from_tps_parts(&parts).unwrap();
    let plain = winners(&pos, 3, &[]);
    let loser: Move = "a5".parse().unwrap();
    let occupied: Move = "a1".parse().unwrap();
    assert_eq!(
        winners(&pos, 3, &[loser, occupied])
            .iter()
            .map(|m| m.raw())
            .collect::<Vec<_>>(),
        plain.iter().map(|m| m.raw()).collect::<Vec<_>>()
    );
}
