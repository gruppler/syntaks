//! The sizes the engine does not have, and the rules a random game is slow
//! to reach.

use tak_checker::check;

fn tak(tps: &str, size: u32) -> bool {
    check(tps, size, None).unwrap()
}

#[test]
fn a_row_one_flat_short_is_tak_on_every_size() {
    for n in 3..=8u32 {
        let row = format!("{},x", vec!["1"; n as usize - 1].join(","));
        let empty = format!("x{n}");
        let mut rows = vec![empty; n as usize - 1];
        rows.push(row);
        let board = rows.join("/");
        // White just moved: tak. Black just moved: white's threat is not theirs.
        assert!(tak(&format!("{board} 2 9"), n), "size {n}");
        assert!(!tak(&format!("{board} 1 9"), n), "size {n}");
    }
}

#[test]
fn an_empty_board_is_not_tak() {
    for n in 3..=8u32 {
        let board = vec![format!("x{n}"); n as usize].join("/");
        assert!(!tak(&format!("{board} 1 1"), n));
    }
}

#[test]
fn a_spread_can_complete_the_road() {
    // White's stack on b1 spreads right along the first rank, a piece each
    // on c1 and d1, and leaves a white flat behind.
    assert!(tak("x4/x4/x4/1,2111,x2 2 9", 4));
    // One piece on b1 reaches c1 and leaves b1 empty; a flat on c1 is still
    // a square short.
    assert!(!tak("x4/x4/x4/1,1,x2 2 9", 4));
}

#[test]
fn a_wall_blocks_and_a_lone_capstone_flattens_it() {
    // White's first rank on an 8x8 is whole but for a black wall on d1.
    // A capstone on d2 comes down on it.
    assert!(tak("x8/x8/x8/x8/x8/x8/x3,1C,x4/1,1,1,2S,1,1,1,1 2 20", 8));
    // A flat there cannot.
    assert!(!tak("x8/x8/x8/x8/x8/x8/x3,1,x4/1,1,1,2S,1,1,1,1 2 20", 8));
    // Nor can a white wall, though it is white's own.
    assert!(!tak("x8/x8/x8/x8/x8/x8/x3,1S,x4/1,1,1,2S,1,1,1,1 2 20", 8));
    // A capstone on a stack does, by leaving the rest of the stack behind.
    assert!(tak("x8/x8/x8/x8/x8/x8/x3,221C,x4/1,1,1,2S,1,1,1,1 2 20", 8));
}

#[test]
fn a_standing_stone_is_not_part_of_a_road() {
    assert!(!tak("x5/x5/x5/x5/1,1,1,1S,2 2 9", 5));
}

#[test]
fn no_reserves_means_no_placement() {
    let tps = "x3/x3/1,1,x 2 9";
    assert!(tak(tps, 3));
    // Both of white's stones are on the board
    assert!(!check(tps, 3, Some([(2, 0), (10, 0)])).unwrap());
}

#[test]
fn a_finished_game_is_not_tak() {
    assert!(!tak("x3/x3/1,1,1 2 9", 3));
}

#[test]
fn a_tall_stack_on_an_8x8_is_read() {
    // 70 pieces on one square: more than a 64-bit stack would hold
    let stack = "12".repeat(35);
    let tps = format!("x8/x8/x8/x8/x8/x8/x8/{stack},x7 2 60");
    assert!(!tak(&tps, 8));
}
