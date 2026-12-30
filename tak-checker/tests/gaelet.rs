//! Which roads at the end of a line are only there because of a flat win.

use std::sync::atomic::Ordering;
use syntaks::board::{set_standard_reserves, FlatCountOutcome, Position, KOMI_HALF};
use syntaks::core::SIZE;
use syntaks::movegen::generate_moves;
use syntaks::takmove::Move;
use tak_checker::check_gaelet;

fn gaelet(tps: &str, size: u32) -> bool {
    check_gaelet(tps, size, 0.0, None).unwrap()
}

#[test]
fn blocking_the_road_loses_on_flats() {
    assert!(gaelet("2,1,2,1/1,2S,1,2/2,1,2,x/1,1,x,1 2 9", 4));
}

#[test]
fn blocking_the_road_would_not_lose_on_flats() {
    // The same shape with black ahead, by the board or by komi.
    assert!(!gaelet("2,2,2,1/2,2S,1,2/2,1,2,x/1,1,x,1 2 9", 4));
    assert!(!check_gaelet("2,1,2,1/1,2S,1,2/2,1,2,x/1,1,x,1 2 9", 4, 4.0, None).unwrap());
}

#[test]
fn a_road_nothing_stops_is_a_road_win() {
    // Two threats, taken with the last piece on the last square.
    assert!(!gaelet("x,1S,1S,1S/1,1S,1S,1S/1,1S,1S,1S/1,1,1,x 2 15", 4));
    // A block at c1 lets white capture b3 for a road.
    assert!(!gaelet("2,1,2,1/1,2,1,2/2,1,2,x/1,1,x,1 2 9", 4));
}

#[test]
fn ending_the_game_on_flats_is_no_way_out() {
    // White's last piece would block the road at a2, but it ends the game
    // there and then, a ply sooner than the road.
    assert!(!gaelet(
        "2,x3,21S,x/2,x2,12,1,x/2,2,2S,x,1111121C,x/2,2S,211121S,x,2,1112S/x2,1212S,x,11,112S/112C,1,x,1112221,x,1 1 55",
        6
    ));
    // Filling d4 loses on flats at once, no later than uncovering white's
    // road does.
    assert!(!gaelet("2,1,2,x/1,2,1,2/1,1,2,1/1,1,12,1 2 9", 4));
}

#[test]
fn a_road_made_for_the_opponent() {
    assert!(!gaelet("x4/x4/x4/1,1,12,1 2 5", 4));
}

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

fn moves(pos: &Position) -> Vec<Move> {
    let mut moves = Vec::new();
    generate_moves(&mut moves, pos);
    moves
}

fn has_any_road(pos: &Position) -> bool {
    pos.has_road(pos.stm()) || pos.has_road(pos.stm().flip())
}

/// The rule, spelled out with the engine's own board.
fn engine_says(pos: &Position) -> bool {
    let winner = pos.stm().flip();
    moves(pos).into_iter().any(|reply| {
        let after = pos.apply_move(reply);
        if has_any_road(&after) || !matches!(after.count_flats(), FlatCountOutcome::None) {
            return false;
        }
        let ends: Vec<_> = moves(&after).into_iter().map(|mv| after.apply_move(mv)).collect();
        !ends.iter().any(|end| end.has_road(winner))
            && ends
                .iter()
                .any(|end| !has_any_road(end) && matches!(end.count_flats(), FlatCountOutcome::Win(p) if p == winner))
    })
}

#[test]
fn agrees_with_the_engine_on_random_endings() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let (mut checked, mut gaelets) = (0, 0);
    for (size, komi) in [(5u8, 0u32), (5, 2), (6, 0), (6, 2)] {
        KOMI_HALF.store(komi * 2, Ordering::Release);
        SIZE.store(size, Ordering::Release);
        set_standard_reserves(size);
        for _ in 0..100 {
            let mut pos = Position::startpos();
            while !has_any_road(&pos) && matches!(pos.count_flats(), FlatCountOutcome::None) {
                let legal = moves(&pos);
                // Mostly placements, so the board fills up
                let mut mv = legal[rng.below(legal.len())];
                if mv.is_spread() && rng.below(4) != 0 {
                    mv = legal[rng.below(legal.len())];
                }
                let tps = pos.tps();
                if tps.matches('x').count() <= 4 {
                    let expected = engine_says(&pos);
                    let got = check_gaelet(&tps, u32::from(size), f64::from(komi), None).unwrap();
                    assert_eq!(got, expected, "size {size}, komi {komi}: {tps}");
                    checked += 1;
                    gaelets += usize::from(expected);
                }
                pos = pos.apply_move(mv);
            }
        }
    }
    assert!(checked > 500 && gaelets > 50, "{checked} checked, {gaelets} gaelets");
    println!("{checked} checked, {gaelets} gaelets");
}
