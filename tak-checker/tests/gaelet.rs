//! Which roads at the end of a line are only there because of a flat win.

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
fn a_road_made_for_the_opponent() {
    // Filling d4 loses on flats, so black uncovers white's road instead.
    assert!(gaelet("2,1,2,x/1,2,1,2/1,1,2,1/1,1,12,1 2 9", 4));
    assert!(!gaelet("x4/x4/x4/1,1,12,1 2 5", 4));
}
