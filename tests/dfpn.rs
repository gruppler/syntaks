//! df-pn against the puzzle corpus and the known quiet tinues.
//!
//! df-pn proves that a win exists and bounds its length; the ordinary search,
//! limited to that bound and reading the proof df-pn left in its table, then
//! finds the shortest line. Both halves are checked here: every known tinue
//! is proven, and the recovered length is the labelled one.
//!
//! Serialized on a lock like `tests/puzzles.rs`, because the board size is a
//! process global.

use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard};
use syntaks::board::{set_standard_reserves, Position};
use syntaks::core::SIZE;
use syntaks::tinue::{
    solve_dfpn, solve_dfpn_within, solve_with_tt, DfpnResult, DfpnTt, Limits, TinueResult, TinueScope, Tt,
};

static SIZE_LOCK: Mutex<()> = Mutex::new(());

#[must_use]
fn lock_size() -> MutexGuard<'static, ()> {
    SIZE_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

const PUZZLES: &str = include_str!("data/puzzles.txt");
const QUIET: &str = include_str!("data/quiet-tinues.txt");

fn position(size: u8, tps: &str) -> Position {
    SIZE.store(size, Ordering::Release);
    set_standard_reserves(size);
    let parts: Vec<&str> = tps.split_whitespace().collect();
    Position::from_tps_parts(&parts).unwrap_or_else(|e| panic!("tps parse failed for {tps:?}: {e:?}"))
}

/// Prove `pos` by df-pn and, where `shorten`, recover the shortest win.
/// Returns the bound df-pn gave and the length the ordinary search found
/// within it, if asked.
fn prove_then_shorten(
    pos: &Position,
    max_nodes: u64,
    shorten: bool,
    tps: &str,
) -> (u32, Option<u32>) {
    let mut tt = Tt::new(20);
    let mut dtt = DfpnTt::new(20);
    let limits = Limits {
        max_nodes,
        ..Default::default()
    };
    let (result, _) = solve_dfpn(pos, &limits, &mut dtt, &mut tt);
    let bound = match result {
        DfpnResult::Proven {
            plies,
            first_move,
            pv,
        } => {
            assert!(pos.is_legal(first_move), "illegal first move for {tps}");
            // The proof's line plays out to the attacker's road.
            assert_eq!(pv.first(), Some(&first_move), "pv start for {tps}");
            assert!(pv.len() as u32 <= plies, "pv longer than bound for {tps}");
            let mut cur = pos.clone();
            for &mv in &pv {
                assert!(cur.is_legal(mv), "illegal pv move {mv} for {tps}");
                cur = cur.apply_move(mv);
            }
            assert!(cur.has_road(pos.stm()), "pv ends without a road for {tps}");
            assert_eq!(plies % 2, 1, "a win for the side to move is odd: {tps}");
            plies
        }
        other => panic!("df-pn did not prove {tps}: {other:?}"),
    };
    if !shorten {
        return (bound, None);
    }

    let limits = Limits {
        max_plies: bound,
        scope: TinueScope::Full,
        find_all_winners: false,
        ..Default::default()
    };
    match solve_with_tt(pos, &limits, &mut tt).0 {
        TinueResult::Tinue { plies, pv, .. } => {
            assert_eq!(pv.len() as u32, plies, "pv length for {tps}");
            (bound, Some(plies))
        }
        other => panic!("no win within df-pn's bound of {bound} for {tps}: {other:?}"),
    }
}

fn cases(fixture: &'static str, skip_fields: usize) -> Vec<(u8, u32, &'static str)> {
    fixture
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let mut parts = line.splitn(3 + skip_fields, ' ');
            let size: u8 = parts.next()?.parse().ok()?;
            let plies: u32 = parts.next()?.parse().ok()?;
            for _ in 0..skip_fields {
                parts.next()?;
            }
            Some((size, plies, parts.next()?))
        })
        .collect()
}

/// `shorten_to`: recover the shortest win for cases labelled this long or
/// shorter. The ordinary search over every move takes as long there as it
/// does without df-pn, which for the deeper cases is minutes.
fn run(
    fixture: &'static str,
    skip_fields: usize,
    max_plies: u32,
    shorten_to: u32,
    max_nodes: u64,
) {
    let _guard = lock_size();
    let cases = cases(fixture, skip_fields);
    let mut checked = 0;
    for (size, expected, tps) in cases {
        if expected > max_plies {
            continue;
        }
        let pos = position(size, tps);
        let (bound, plies) = prove_then_shorten(&pos, max_nodes, expected <= shorten_to, tps);
        assert!(bound >= expected, "bound {bound} below the labelled {expected} for {tps}");
        if let Some(plies) = plies {
            assert_eq!(plies, expected, "shortest win for {tps}");
        }
        checked += 1;
    }
    assert!(checked > 0, "the fixture produced no cases");
}

#[test]
fn proves_the_corpus_and_recovers_its_lengths() {
    run(PUZZLES, 0, 5, 5, 5_000_000);
}

#[test]
#[ignore]
fn proves_the_deeper_corpus() {
    run(PUZZLES, 0, 7, 7, 20_000_000);
}

/// Each line's third field is the quiet first move, which is not needed here.
#[test]
fn proves_the_quiet_tinues() {
    run(QUIET, 1, 9, 5, 20_000_000);
}

#[test]
#[ignore]
fn recovers_the_quiet_tinues_lengths() {
    run(QUIET, 1, 9, 9, 200_000_000);
}

/// A position already won or lost on the board is not a tinue.
#[test]
fn a_finished_game_is_disproven() {
    let _guard = lock_size();
    let pos = position(5, "1,1,1,1,1/x5/x5/x5/2,2,2,2,x 2 6");
    let mut tt = Tt::new(16);
    let mut dtt = DfpnTt::new(16);
    let (result, _) = solve_dfpn(&pos, &Limits::default(), &mut dtt, &mut tt);
    assert!(matches!(result, DfpnResult::Disproven), "{result:?}");
}

/// A budget that runs out reports so, and the same tables carry on from it.
#[test]
fn a_spent_budget_aborts_and_resumes() {
    let _guard = lock_size();
    let (size, _, tps) = cases(QUIET, 1)[0];
    let pos = position(size, tps);
    let mut tt = Tt::new(20);
    let mut dtt = DfpnTt::new(20);
    let small = Limits {
        max_nodes: 50,
        ..Default::default()
    };
    let (first, _) = solve_dfpn(&pos, &small, &mut dtt, &mut tt);
    assert!(matches!(first, DfpnResult::Aborted { .. }), "{first:?}");

    let mut rounds = 0;
    loop {
        let chunk = Limits {
            max_nodes: 20_000,
            ..Default::default()
        };
        match solve_dfpn(&pos, &chunk, &mut dtt, &mut tt).0 {
            DfpnResult::Proven { .. } => break,
            DfpnResult::Aborted { .. } => rounds += 1,
            DfpnResult::Disproven => panic!("disproved a known tinue: {tps}"),
        }
        assert!(rounds < 5_000, "never finished in chunks: {tps}");
    }
}

/// Prove `pos` by df-pn over tak chains only. Returns the bound, or `None`
/// where it did not prove a win.
fn prove_tak_chain(pos: &Position, max_nodes: u64, tt: &mut Tt, tps: &str) -> Option<u32> {
    let mut dtt = DfpnTt::new(20);
    let limits = Limits {
        max_nodes,
        scope: TinueScope::TakChain,
        ..Default::default()
    };
    match solve_dfpn(pos, &limits, &mut dtt, tt).0 {
        DfpnResult::Proven {
            plies,
            first_move,
            pv,
        } => {
            assert_eq!(pv.first(), Some(&first_move), "pv start for {tps}");
            let mut cur = pos.clone();
            for &mv in &pv {
                assert!(cur.is_legal(mv), "illegal pv move {mv} for {tps}");
                cur = cur.apply_move(mv);
            }
            assert!(cur.has_road(pos.stm()), "pv ends without a road for {tps}");
            Some(plies)
        }
        _ => None,
    }
}

fn tak_chain_search(pos: &Position, max_plies: u32, tt: &mut Tt) -> Option<u32> {
    let limits = Limits {
        max_plies,
        scope: TinueScope::TakChain,
        find_all_winners: false,
        ..Default::default()
    };
    match solve_with_tt(pos, &limits, tt).0 {
        TinueResult::Tinue { plies, .. } => Some(plies),
        _ => None,
    }
}

/// Over tak chains, df-pn proves every win the ordinary tak-chain search
/// finds, and every win it proves the ordinary search confirms on a table of
/// its own, so neither is taking the other's word for it.
#[test]
fn tak_chain_proofs_agree_with_the_tak_chain_search() {
    let _guard = lock_size();
    let mut proven = 0;
    for (size, expected, tps) in cases(PUZZLES, 0) {
        if expected > 7 {
            continue;
        }
        let pos = position(size, tps);
        let searched = tak_chain_search(&pos, expected, &mut Tt::new(20));
        let bound = prove_tak_chain(&pos, 5_000_000, &mut Tt::new(20), tps);
        if let Some(plies) = searched {
            let bound = bound.unwrap_or_else(|| panic!("df-pn missed a tak-chain win: {tps}"));
            assert!(bound >= plies, "bound {bound} below the win's {plies}: {tps}");
            proven += 1;
        }
        if let Some(bound) = bound.filter(|&b| b <= 9) {
            let confirmed = tak_chain_search(&pos, bound, &mut Tt::new(20));
            assert!(confirmed.is_some(), "no tak-chain win within {bound}: {tps}");
        }
    }
    assert!(proven > 0, "the corpus held no tak-chain wins");
}

/// A quiet tinue's first move threatens nothing, so a tak-chain proof of the
/// same position has to start some other way.
#[test]
fn tak_chain_proofs_never_start_quietly() {
    let _guard = lock_size();
    for line in QUIET.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.splitn(4, ' ');
        let size: u8 = parts.next().unwrap().parse().unwrap();
        let plies: u32 = parts.next().unwrap().parse().unwrap();
        let quiet = parts.next().unwrap();
        let tps = parts.next().unwrap();
        if plies > 7 {
            continue;
        }
        let pos = position(size, tps);
        let mut dtt = DfpnTt::new(20);
        let limits = Limits {
            max_nodes: 200_000,
            scope: TinueScope::TakChain,
            ..Default::default()
        };
        if let DfpnResult::Proven { first_move, .. } =
            solve_dfpn(&pos, &limits, &mut dtt, &mut Tt::new(20)).0
        {
            assert_ne!(first_move.to_string(), quiet, "quiet first move for {tps}");
        }
    }
}

/// Boris's Puzzle 4: a tak-chain tinue 15 plies long, which the ordinary
/// tak-chain search needs minutes to reach and df-pn proves in a few
/// thousand nodes.
#[test]
fn proves_a_deep_tak_chain_tinue() {
    let _guard = lock_size();
    let tps = "x,12,x,2,2,1/1,1221,11,x,2S,2/x,2,22C,x2,2/2,x,221,x,1211C,x/2,12S,1,1,1,11/2,2,x2,1,x 1 25";
    let pos = position(6, tps);
    let bound = prove_tak_chain(&pos, 100_000, &mut Tt::new(20), tps);
    assert!(bound.is_some_and(|b| b >= 15), "{bound:?}");
}

/// Asked for a win within a bound, df-pn finds one no longer than that where
/// the labelled length fits, and none where the bound is two plies short.
#[test]
fn a_bound_on_the_length_is_kept() {
    let _guard = lock_size();
    let mut checked = 0;
    for (fixture, skip) in [(PUZZLES, 0), (QUIET, 1)] {
        for (size, expected, tps) in cases(fixture, skip) {
            if !(3..=5).contains(&expected) {
                continue;
            }
            let pos = position(size, tps);
            let limits = Limits {
                max_nodes: 5_000_000,
                ..Default::default()
            };
            let within = |plies| {
                solve_dfpn_within(&pos, &limits, Some(plies), &mut DfpnTt::new(20), &mut Tt::new(20)).0
            };
            match within(expected) {
                DfpnResult::Proven { plies, pv, .. } => {
                    assert_eq!(plies, expected, "length within the bound for {tps}");
                    assert!(pv.len() as u32 <= plies, "pv longer than the bound for {tps}");
                }
                other => panic!("no win within {expected} for {tps}: {other:?}"),
            }
            let short = within(expected - 2);
            assert!(
                matches!(short, DfpnResult::Disproven),
                "a win within {} for {tps}: {short:?}",
                expected - 2
            );
            checked += 1;
        }
    }
    assert!(checked > 0, "no cases");
}

/// One table serves searches with different bounds without one reading
/// another's results as its own.
#[test]
fn bounds_share_a_table() {
    let _guard = lock_size();
    let (size, expected, tps) = cases(PUZZLES, 0)
        .into_iter()
        .find(|&(_, plies, _)| plies == 5)
        .expect("a 5-ply puzzle");
    let pos = position(size, tps);
    let limits = Limits::default();
    let mut tt = Tt::new(20);
    let mut dtt = DfpnTt::new(20);
    for bound in [3, 5, 3, 7, 5] {
        let (result, _) = solve_dfpn_within(&pos, &limits, Some(bound), &mut dtt, &mut tt);
        if bound < expected {
            assert!(matches!(result, DfpnResult::Disproven), "within {bound}: {result:?}");
        } else {
            assert!(
                matches!(result, DfpnResult::Proven { plies, .. } if plies <= bound),
                "within {bound}: {result:?}"
            );
        }
    }
}

/// Boris's Puzzle 4 again: its shortest win is 11 plies and not a tak chain,
/// since the second move threatens nothing. Minutes long, so not run by
/// default.
#[test]
#[ignore]
fn shortens_a_tak_chain_tinue_to_a_quieter_one() {
    let _guard = lock_size();
    let tps = "x,12,x,2,2,1/1,1221,11,x,2S,2/x,2,22C,x2,2/2,x,221,x,1211C,x/2,12S,1,1,1,11/2,2,x2,1,x 1 25";
    let pos = position(6, tps);
    let limits = Limits {
        max_nodes: 2_000_000,
        ..Default::default()
    };
    let (result, _) =
        solve_dfpn_within(&pos, &limits, Some(13), &mut DfpnTt::new(20), &mut Tt::new(20));
    match result {
        DfpnResult::Proven { plies, first_move, .. } => {
            assert_eq!(plies, 11);
            assert_eq!(first_move.to_string(), "3e3+21");
        }
        other => panic!("{other:?}"),
    }
}
