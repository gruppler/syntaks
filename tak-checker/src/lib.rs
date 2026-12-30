//! Is a Tak position "in tak"? That is: could the player who just moved
//! complete a road with their next move, if the opponent did nothing?
//!
//! One question, asked of one position, with no search and no tables. It is
//! the scan the tinue solver in this repository runs at every node
//! (`Searcher::road_in_1_move`), written again to stand alone: its own
//! minimal position, read straight from TPS, so that it covers every board
//! size from 3 to 8 where the engine's board is built for 5 to 7, and so
//! that it compiles to a few kilobytes of wasm.
//!
//! No move list is built. A flat or capstone on an empty square adds exactly
//! that square to the mover's road squares, so placements are asked of the
//! empty squares. A spread changes only the squares along its line and the
//! one it leaves, so a line is walked only where a road would exist with all
//! of those at once.

use wasm_bindgen::prelude::*;

pub const MIN_SIZE: u32 = 3;
pub const MAX_SIZE: u32 = 8;

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Top {
    Flat,
    Wall,
    Cap,
}

#[derive(Clone, Debug, Default)]
struct Stack {
    /// Owners from the bottom up: 0 for player 1, 1 for player 2.
    owners: Vec<u8>,
    top: Option<Top>,
}

#[derive(Clone, Debug)]
struct Position {
    n: u32,
    /// Row-major from a1: index = rank * n + file.
    squares: Vec<Stack>,
    /// The player to move: 0 or 1.
    stm: u8,
    /// Plies played before this position.
    ply: u32,
}

/// Flats and capstones each player starts with on a board of size `n`.
pub fn standard_reserves(n: u32) -> (u32, u32) {
    match n {
        3 => (10, 0),
        4 => (15, 0),
        5 => (21, 1),
        6 => (30, 1),
        7 => (40, 2),
        _ => (50, 2),
    }
}

fn parse(tps: &str, n: u32) -> Result<Position, String> {
    if !(MIN_SIZE..=MAX_SIZE).contains(&n) {
        return Err(format!("unsupported size {n} (3 to 8)"));
    }
    let mut parts = tps.split_whitespace();
    let board = parts.next().ok_or("empty TPS")?;
    let stm = match parts.next() {
        Some("1") => 0,
        Some("2") => 1,
        other => return Err(format!("bad player to move {other:?}")),
    };
    let number: u32 = parts
        .next()
        .ok_or("missing move number")?
        .parse()
        .map_err(|_| "bad move number".to_string())?;
    if number == 0 {
        return Err("bad move number".into());
    }

    let rows: Vec<&str> = board.split('/').collect();
    if rows.len() != n as usize {
        return Err(format!("{} rows on a board of {n}", rows.len()));
    }
    let mut squares = vec![Stack::default(); (n * n) as usize];
    // TPS lists the top rank first.
    for (row, text) in rows.iter().enumerate() {
        let rank = n as usize - 1 - row;
        let mut file = 0usize;
        for cell in text.split(',') {
            if let Some(count) = cell.strip_prefix('x') {
                let count: usize = if count.is_empty() {
                    1
                } else {
                    count.parse().map_err(|_| format!("bad cell {cell:?}"))?
                };
                file += count;
                continue;
            }
            if file >= n as usize {
                return Err(format!("row {text:?} is too long"));
            }
            let (pieces, top) = match cell.as_bytes().last() {
                Some(b'S') => (&cell[..cell.len() - 1], Top::Wall),
                Some(b'C') => (&cell[..cell.len() - 1], Top::Cap),
                _ => (cell, Top::Flat),
            };
            let mut owners = Vec::with_capacity(pieces.len());
            for c in pieces.bytes() {
                owners.push(match c {
                    b'1' => 0,
                    b'2' => 1,
                    _ => return Err(format!("bad cell {cell:?}")),
                });
            }
            if owners.is_empty() {
                return Err(format!("bad cell {cell:?}"));
            }
            squares[rank * n as usize + file] = Stack { owners, top: Some(top) };
            file += 1;
        }
        if file != n as usize {
            return Err(format!("row {text:?} has {file} squares"));
        }
    }

    Ok(Position {
        n,
        squares,
        stm,
        ply: (number - 1) * 2 + u32::from(stm),
    })
}

/// Bitboard helpers for a board of size `n`, bit = rank * n + file.
#[derive(Copy, Clone)]
struct Geometry {
    n: u32,
    all: u64,
    left: u64,
    right: u64,
    bottom: u64,
    top: u64,
}

impl Geometry {
    fn new(n: u32) -> Self {
        let all = if n * n == 64 { u64::MAX } else { (1u64 << (n * n)) - 1 };
        let mut left = 0u64;
        for rank in 0..n {
            left |= 1u64 << (rank * n);
        }
        let bottom = (1u64 << n) - 1;
        Self {
            n,
            all,
            left,
            right: left << (n - 1),
            bottom,
            top: bottom << (n * (n - 1)),
        }
    }

    fn grow(&self, bb: u64) -> u64 {
        let n = self.n;
        (bb | (bb << n) | (bb >> n) | ((bb & !self.right) << 1) | ((bb & !self.left) >> 1)) & self.all
    }

    fn connects(&self, squares: u64, from: u64, to: u64) -> bool {
        let mut reached = squares & from;
        while reached != 0 {
            if reached & to != 0 {
                return true;
            }
            let next = self.grow(reached) & squares;
            if next == reached {
                return false;
            }
            reached = next;
        }
        false
    }

    /// Whether `squares` join two opposite edges.
    fn has_road(&self, squares: u64) -> bool {
        self.connects(squares, self.left, self.right) || self.connects(squares, self.bottom, self.top)
    }
}

const DIRS: [(i32, i32); 4] = [(0, 1), (0, -1), (-1, 0), (1, 0)];

impl Position {
    fn road_squares(&self, player: u8) -> u64 {
        let mut bb = 0u64;
        for (i, stack) in self.squares.iter().enumerate() {
            if matches!(stack.top, Some(Top::Flat | Top::Cap)) && stack.owners.last() == Some(&player) {
                bb |= 1u64 << i;
            }
        }
        bb
    }

    fn on_board(&self, player: u8) -> (u32, u32) {
        let (mut flats, mut caps) = (0, 0);
        for stack in &self.squares {
            let height = stack.owners.len();
            for (i, &owner) in stack.owners.iter().enumerate() {
                if owner != player {
                    continue;
                }
                if i + 1 == height && stack.top == Some(Top::Cap) {
                    caps += 1;
                } else {
                    flats += 1;
                }
            }
        }
        (flats, caps)
    }

    /// Whether `player`, were it their turn, has a move that completes a
    /// road of their own. `reserves` is what they started with.
    fn road_in_1(&self, player: u8, reserves: (u32, u32)) -> bool {
        let geo = Geometry::new(self.n);
        let roads = self.road_squares(player);
        let n = self.n as i32;

        // Placements. In the first two plies a player places the opponent's
        // flat, and no road is that close anyway.
        if self.ply >= 2 {
            let (flats, caps) = self.on_board(player);
            if flats < reserves.0 || caps < reserves.1 {
                let mut empty = 0u64;
                for (i, stack) in self.squares.iter().enumerate() {
                    if stack.top.is_none() {
                        empty |= 1u64 << i;
                    }
                }
                if geo.has_road(roads | empty) {
                    let mut rest = empty;
                    while rest != 0 {
                        let sq = rest & rest.wrapping_neg();
                        rest ^= sq;
                        if geo.has_road(roads | sq) {
                            return true;
                        }
                    }
                }
            }
        } else {
            return false;
        }

        // Spreads.
        for (src, stack) in self.squares.iter().enumerate() {
            let Some(top) = stack.top else { continue };
            if stack.owners.last() != Some(&player) {
                continue;
            }
            let height = stack.owners.len();
            let carry = height.min(self.n as usize);
            let (file, rank) = (src as i32 % n, src as i32 / n);

            for (df, dr) in DIRS {
                // The squares the stack can move onto, and whether the last
                // of them is a wall that only a lone capstone may flatten.
                let mut line: Vec<usize> = Vec::with_capacity(carry);
                let mut smash = false;
                let (mut f, mut r) = (file + df, rank + dr);
                while line.len() < carry && (0..n).contains(&f) && (0..n).contains(&r) {
                    let sq = (r * n + f) as usize;
                    match self.squares[sq].top {
                        Some(Top::Cap) => break,
                        Some(Top::Wall) => {
                            if top == Top::Cap {
                                line.push(sq);
                                smash = true;
                            }
                            break;
                        }
                        _ => line.push(sq),
                    }
                    f += df;
                    r += dr;
                }
                if line.is_empty() {
                    continue;
                }

                // Nothing along this line can matter unless a road exists
                // with every square it touches turned to the player's.
                let mut touched = 1u64 << src;
                for &sq in &line {
                    touched |= 1u64 << sq;
                }
                if !geo.has_road(roads | touched) {
                    continue;
                }

                // Every way of carrying 1..=carry pieces and dropping at
                // least one on each of the first `dist` squares.
                let mut drops = vec![0usize; line.len()];
                for taken in 1..=carry {
                    for dist in 1..=line.len().min(taken) {
                        let smashing = smash && dist == line.len();
                        if self.spreads_complete_road(
                            &geo,
                            roads,
                            player,
                            src,
                            top,
                            &line[..dist],
                            taken,
                            smashing,
                            &mut drops,
                            0,
                            taken,
                        ) {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    /// Try each split of `left` pieces over `line[at..]`, at least one per
    /// square, and report whether any completes a road.
    #[allow(clippy::too_many_arguments)]
    fn spreads_complete_road(
        &self,
        geo: &Geometry,
        roads: u64,
        player: u8,
        src: usize,
        top: Top,
        line: &[usize],
        taken: usize,
        smashing: bool,
        drops: &mut [usize],
        at: usize,
        left: usize,
    ) -> bool {
        let remaining = line.len() - at;
        if remaining == 1 {
            // A wall is flattened only by the capstone on its own.
            if smashing && left != 1 {
                return false;
            }
            drops[at] = left;
            return self.spread_makes_road(geo, roads, player, src, top, line, taken, drops);
        }
        // Leave at least one piece for each square still to come.
        for count in 1..=left - (remaining - 1) {
            drops[at] = count;
            if self.spreads_complete_road(
                geo,
                roads,
                player,
                src,
                top,
                line,
                taken,
                smashing,
                drops,
                at + 1,
                left - count,
            ) {
                return true;
            }
        }
        false
    }

    #[allow(clippy::too_many_arguments)]
    fn spread_makes_road(
        &self,
        geo: &Geometry,
        mut roads: u64,
        player: u8,
        src: usize,
        top: Top,
        line: &[usize],
        taken: usize,
        drops: &[usize],
    ) -> bool {
        let owners = &self.squares[src].owners;
        let height = owners.len();

        // What is left behind: a flat, whoever's it is, or nothing.
        roads &= !(1u64 << src);
        if height > taken && owners[height - taken - 1] == player {
            roads |= 1u64 << src;
        }

        // The carried pieces come off the bottom of the hand first.
        let mut next = height - taken;
        for (i, &sq) in line.iter().enumerate() {
            next += drops[i];
            let owner = owners[next - 1];
            let last = i + 1 == line.len();
            let is_road = owner == player && (!last || top != Top::Wall);
            if is_road {
                roads |= 1u64 << sq;
            } else {
                roads &= !(1u64 << sq);
            }
        }
        geo.has_road(roads)
    }
}

/// The end of a line that a road closes: whether the loser could have stopped
/// that road, but only by losing on flats.
impl Position {
    fn empties(&self) -> u32 {
        self.squares.iter().filter(|s| s.top.is_none()).count() as u32
    }

    /// `player`'s flats and capstones still to place.
    fn left(&self, player: u8, reserves: &[(u32, u32); 2]) -> (u32, u32) {
        let (flats, caps) = self.on_board(player);
        let start = reserves[player as usize];
        (start.0.saturating_sub(flats), start.1.saturating_sub(caps))
    }

    /// Whether `player` is ahead on flats. `komi` is player 2's, or player
    /// 1's when negative.
    fn leads(&self, player: u8, komi: f64) -> bool {
        let mut lead = -komi;
        for stack in &self.squares {
            if stack.top == Some(Top::Flat) {
                lead += if stack.owners.last() == Some(&0) { 1.0 } else { -1.0 };
            }
        }
        if player == 0 {
            lead > 0.0
        } else {
            lead < 0.0
        }
    }

    /// Whether some spread of `player`'s leaves a position `test` accepts.
    /// The position is played on in place, and put back before returning.
    fn any_spread(&mut self, player: u8, test: &mut dyn FnMut(&mut Position) -> bool) -> bool {
        let n = self.n as i32;
        for src in 0..self.squares.len() {
            if self.squares[src].owners.last() != Some(&player) {
                continue;
            }
            let carry = self.squares[src].owners.len().min(self.n as usize);
            let (file, rank) = (src as i32 % n, src as i32 / n);
            for (df, dr) in DIRS {
                for taken in 1..=carry {
                    let stack = &mut self.squares[src];
                    let top = stack.top;
                    let hand = stack.owners.split_off(stack.owners.len() - taken);
                    stack.top = if stack.owners.is_empty() { None } else { Some(Top::Flat) };
                    let found = self.any_drop(&hand, top, (file + df, rank + dr), (df, dr), test);
                    let stack = &mut self.squares[src];
                    stack.owners.extend_from_slice(&hand);
                    stack.top = top;
                    if found {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Each way of dropping `hand`, bottom first, from the square `at` on.
    fn any_drop(
        &mut self,
        hand: &[u8],
        top: Option<Top>,
        at: (i32, i32),
        dir: (i32, i32),
        test: &mut dyn FnMut(&mut Position) -> bool,
    ) -> bool {
        let n = self.n as i32;
        if !(0..n).contains(&at.0) || !(0..n).contains(&at.1) {
            return false;
        }
        let sq = (at.1 * n + at.0) as usize;
        let under = self.squares[sq].top;
        match under {
            Some(Top::Cap) => return false,
            // A wall is flattened only by a capstone on its own.
            Some(Top::Wall) if top != Some(Top::Cap) || hand.len() > 1 => return false,
            _ => {}
        }
        let height = self.squares[sq].owners.len();
        let mut found = false;
        for count in 1..=hand.len() {
            let last = count == hand.len();
            self.squares[sq].owners.push(hand[count - 1]);
            self.squares[sq].top = if last { top } else { Some(Top::Flat) };
            found = if last {
                test(self)
            } else {
                self.any_drop(&hand[count..], top, (at.0 + dir.0, at.1 + dir.1), dir, test)
            };
            if found {
                break;
            }
        }
        self.squares[sq].owners.truncate(height);
        self.squares[sq].top = under;
        found
    }

    /// Whether some move of `player`'s leaves a position `test` accepts.
    fn any_move(
        &mut self,
        player: u8,
        reserves: &[(u32, u32); 2],
        test: &mut dyn FnMut(&mut Position) -> bool,
    ) -> bool {
        let (flats, caps) = self.left(player, reserves);
        for sq in 0..self.squares.len() {
            if self.squares[sq].top.is_some() {
                continue;
            }
            for (top, left) in [(Top::Flat, flats), (Top::Wall, flats), (Top::Cap, caps)] {
                if left == 0 {
                    continue;
                }
                self.squares[sq].owners.push(player);
                self.squares[sq].top = Some(top);
                let found = test(self);
                self.squares[sq].owners.pop();
                self.squares[sq].top = None;
                if found {
                    return true;
                }
            }
        }
        self.any_spread(player, test)
    }

    /// Whether `player` wins on flats by placing their last piece, or a piece
    /// on the last square. Which square makes no difference to the count.
    fn flat_win_by_placing(&mut self, player: u8, reserves: &[(u32, u32); 2], komi: f64) -> bool {
        let (flats, caps) = self.left(player, reserves);
        if flats + caps == 0 || (flats + caps > 1 && self.empties() > 1) {
            return false;
        }
        let Some(sq) = self.squares.iter().position(|s| s.top.is_none()) else {
            return false;
        };
        self.squares[sq].owners.push(player);
        self.squares[sq].top = Some(if flats > 0 { Top::Flat } else { Top::Cap });
        let wins = self.leads(player, komi);
        self.squares[sq].owners.pop();
        self.squares[sq].top = None;
        wins
    }

    /// Whether every empty square is on one rank or file, as they have to be
    /// for a spread to cover them all.
    fn empties_in_line(&self) -> bool {
        let n = self.n as usize;
        let mut empty = (0..self.squares.len()).filter(|&sq| self.squares[sq].top.is_none());
        let Some(first) = empty.next() else {
            return false;
        };
        let (mut rank, mut file) = (true, true);
        for sq in empty {
            rank &= sq / n == first / n;
            file &= sq % n == first % n;
        }
        rank || file
    }

    /// Whether `player` wins on flats by a spread that covers every empty
    /// square.
    fn flat_win_by_spread(&mut self, player: u8, komi: f64) -> bool {
        let geo = Geometry::new(self.n);
        self.any_spread(player, &mut |after| {
            after.empties() == 0 && after.leads(player, komi) && !geo.has_road(after.road_squares(player ^ 1))
        })
    }

    /// Whether the player to move, whose opponent is about to have a road,
    /// has a move that leaves no road at once and loses on flats to the
    /// opponent's next move.
    ///
    /// A move that ends the game on flats itself, by the last piece or the
    /// last square, is no way out: it loses on the spot, sooner than the road
    /// does. The engine's tinue solver has it the same way.
    fn road_avoidable_on_flats(&mut self, reserves: &[(u32, u32); 2], komi: f64) -> bool {
        let loser = self.stm;
        let winner = loser ^ 1;
        let total = |(flats, caps): (u32, u32)| flats + caps;
        // Colors are swapped in the first two plies; and one spread covers at
        // most n - 1 empty squares, so most positions are too far from a flat
        // ending for any of this.
        if self.ply < 2
            || (total(self.left(winner, reserves)) > 1 && self.empties() > 2 * (self.n - 1))
        {
            return false;
        }
        let geo = Geometry::new(self.n);
        self.any_move(loser, reserves, &mut |reply| {
            if geo.has_road(reply.road_squares(loser)) || geo.has_road(reply.road_squares(winner)) {
                return false;
            }
            if reply.empties() == 0 || total(reply.left(loser, reserves)) == 0 {
                return false;
            }
            // The spreads are the slow part, so they are asked last.
            let placing = reply.flat_win_by_placing(winner, reserves, komi);
            (placing || reply.empties_in_line())
                && !reply.road_in_1(winner, reserves[winner as usize])
                && (placing || reply.flat_win_by_spread(winner, komi))
        })
    }
}

/// Whether a road the player to move is about to lose to is only there because
/// of a flat win (a gaelet): some move of theirs stops it, but loses on flats
/// to the opponent's next move.
///
/// `tps` is the position before the loser's last move, whether that move let
/// the road through or completed it. `komi` is in flats, player 2's, or player
/// 1's when negative.
pub fn check_gaelet(tps: &str, size: u32, komi: f64, reserves: Option<[(u32, u32); 2]>) -> Result<bool, String> {
    let mut pos = parse(tps, size)?;
    let standard = standard_reserves(size);
    Ok(pos.road_avoidable_on_flats(&reserves.unwrap_or([standard; 2]), komi))
}

/// Whether the position is in tak: the player who just moved could complete
/// a road with their next move.
///
/// `reserves` gives each player's starting flats and capstones, player 1
/// first; `None` for the standard counts of the board size. A position where
/// a road already stands is not in tak: the game is over.
pub fn check(tps: &str, size: u32, reserves: Option<[(u32, u32); 2]>) -> Result<bool, String> {
    let pos = parse(tps, size)?;
    let geo = Geometry::new(pos.n);
    if geo.has_road(pos.road_squares(0)) || geo.has_road(pos.road_squares(1)) {
        return Ok(false);
    }
    let mover = pos.stm ^ 1;
    let reserves = reserves.map_or(standard_reserves(size), |r| r[mover as usize]);
    // The threat is for the move after the opponent's: one more ply on.
    let mut passed = pos;
    passed.ply += 1;
    Ok(passed.road_in_1(mover, reserves))
}

/// Each player's starting flats and capstones where any are given, with the
/// standard count for one that isn't; `None` where none are.
fn counts(
    size: u32,
    flats1: Option<u32>,
    caps1: Option<u32>,
    flats2: Option<u32>,
    caps2: Option<u32>,
) -> Option<[(u32, u32); 2]> {
    let standard = standard_reserves(size);
    if flats1.is_some() || caps1.is_some() || flats2.is_some() || caps2.is_some() {
        Some([
            (flats1.unwrap_or(standard.0), caps1.unwrap_or(standard.1)),
            (flats2.unwrap_or(standard.0), caps2.unwrap_or(standard.1)),
        ])
    } else {
        None
    }
}

/// [`check`] for JavaScript. The four counts are each player's starting
/// flats and capstones; leave them out for the standard ones.
#[wasm_bindgen]
pub fn is_tak(
    tps: &str,
    size: u32,
    flats1: Option<u32>,
    caps1: Option<u32>,
    flats2: Option<u32>,
    caps2: Option<u32>,
) -> Result<bool, JsValue> {
    let reserves = counts(size, flats1, caps1, flats2, caps2);
    check(tps, size, reserves).map_err(|e| JsValue::from_str(&e))
}

/// [`check_gaelet`] for JavaScript, with the counts as in [`is_tak`].
#[wasm_bindgen]
pub fn is_gaelet(
    tps: &str,
    size: u32,
    komi: f64,
    flats1: Option<u32>,
    caps1: Option<u32>,
    flats2: Option<u32>,
    caps2: Option<u32>,
) -> Result<bool, JsValue> {
    let reserves = counts(size, flats1, caps1, flats2, caps2);
    check_gaelet(tps, size, komi, reserves).map_err(|e| JsValue::from_str(&e))
}
