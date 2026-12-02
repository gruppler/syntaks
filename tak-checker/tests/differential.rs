//! The checker against the engine's own board and move generator, on random
//! positions of every size the engine has: after a pass, does any legal move
//! complete the mover's road?

use std::sync::atomic::Ordering;
use syntaks::board::{set_standard_reserves, FlatCountOutcome, Position};
use syntaks::core::SIZE;
use syntaks::movegen::generate_moves;

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

fn engine_says(pos: &Position) -> bool {
    let mover = pos.stm().flip();
    if pos.has_road(mover) || pos.has_road(mover.flip()) {
        return false;
    }
    let passed = pos.apply_nullmove();
    let mut moves = Vec::new();
    generate_moves(&mut moves, &passed);
    moves.iter().any(|&mv| passed.apply_move(mv).has_road(mover))
}

#[test]
fn agrees_with_the_engine_on_random_positions() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut checked = 0;
    let mut in_tak = 0;
    for size in [5u8, 6, 7] {
        SIZE.store(size, Ordering::Release);
        set_standard_reserves(size);
        for _ in 0..400 {
            let mut pos = Position::startpos();
            let mut moves = Vec::new();
            for _ in 0..120 {
                generate_moves(&mut moves, &pos);
                if moves.is_empty() {
                    break;
                }
                // Lean toward spreads, which are where the difficulty is
                let mut mv = moves[rng.below(moves.len())];
                if !mv.is_spread() && rng.below(3) == 0 {
                    mv = moves[rng.below(moves.len())];
                }
                pos = pos.apply_move(mv);
                let tps = pos.tps();
                let expected = engine_says(&pos);
                let got = tak_checker::check(&tps, u32::from(size), None)
                    .unwrap_or_else(|e| panic!("{e}: {tps}"));
                assert_eq!(got, expected, "size {size}: {tps}");
                checked += 1;
                in_tak += usize::from(expected);
                if pos.has_road(pos.stm()) || pos.has_road(pos.stm().flip()) {
                    break;
                }
                if !matches!(pos.count_flats(), FlatCountOutcome::None) {
                    break;
                }
            }
        }
    }
    assert!(checked > 20_000, "only {checked} positions");
    assert!(in_tak > 500, "only {in_tak} positions in tak");
    eprintln!("{checked} positions, {in_tak} in tak");
}
