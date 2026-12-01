/*
 * syntaks, a TEI Tak engine
 * Copyright (c) 2026 Ciekce
 *
 * Permission is hereby granted, free of charge, to any person obtaining a copy
 * of this software and associated documentation files (the "Software"), to deal
 * in the Software without restriction, including without limitation the rights
 * to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
 * copies of the Software, and to permit persons to whom the Software is
 * furnished to do so, subject to the following conditions:
 *
 * The above copyright notice and this permission notice shall be included in all
 * copies or substantial portions of the Software.
 *
 * THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
 * IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
 * FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
 * AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
 * LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
 * OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
 * SOFTWARE.
 */

//! df-pn: a proof-number search for tinue, over every legal move or over tak
//! chains only.
//!
//! The iterative-deepening search in the parent module picks nodes by depth,
//! which finds the shortest win but walks the whole tree to each depth first.
//! Over every legal move that tree is far too wide: it is why the full scope
//! resolves a quarter of the positions the tak-chain scope does under the
//! same budget. df-pn picks nodes by how hard they look to prove instead, so
//! effort goes to the forcing lines — a reply that leaves one defence costs
//! less to refute than one that leaves forty — whatever their depth.
//!
//! It proves that a win exists and bounds its length; it does not find the
//! shortest one. Every node it proves is copied into the parent module's
//! table as a win within that bound, so a depth-limited pass of the ordinary
//! search afterwards recovers the shortest line and every winning first move
//! at a fraction of its usual cost.
//!
//! Written from the published algorithm: L. V. Allis, *Searching for
//! Solutions in Games and Artificial Intelligence* (1994) for proof numbers,
//! and A. Nagai, *Df-pn Algorithm for Searching AND/OR Trees and Its
//! Applications* (2002) for the depth-first form.
//!
//! # Numbers
//!
//! Each node carries `pn`, the fewest leaves that must be proven to prove the
//! attacker wins from it, and `dn`, the fewest that must be disproven to show
//! they do not. With the attacker to move (an OR node) one winning move is
//! enough: `pn = min(children)`, `dn = sum(children)`. With the defender to
//! move (an AND node) every reply must lose: `pn = sum`, `dn = min`.
//!
//! # Repetition
//!
//! This search has no depth limit to end a line that returns to a position
//! already on it, and Tak positions do repeat, through stack moves. A
//! repetition is scored as a failure for the attacker: a forced win never
//! needs to pass through the same position twice.
//!
//! That makes a disproof depend on the path that led to the node, where the
//! table is keyed on the position alone. So a disproof that leans on a
//! repetition of a position *above* the node is used on that visit and not
//! stored. A proof never leans on a repetition, so every stored proof holds
//! from any path, and the worst a path-dependent disproof could do is miss a
//! win — never claim one.

use super::*;

const INF: u32 = u32::MAX;

/// What an attacker's move that threatens no road costs to try, over one that
/// does, where the search has a bound on the win's length.
///
/// A quiet move frees the defender to play anything, so the position after
/// it takes many times the work to prove, and a search that prices it like a
/// threat spends itself on quiet moves at every turn. Priced up, a win with
/// one quiet move in it is found little later than a tak chain: on a 6x6
/// position with a 15-ply tak-chain tinue and an 11-ply win whose second
/// move is quiet, the search for a win within 11 found it in 329,000 nodes at
/// this cost and not within 150 seconds at none.
///
/// Not applied without a bound. There it made the quiet-first corpus up to
/// twice as slow, and a win it helps with has a tak-chain proof to start
/// from.
const QUIET_COST: u32 = 16;

/// Deepest line followed. Lines this long are scored as a failure for the
/// attacker, which is never stored (see the module notes on repetition).
const MAX_PLY: usize = 96;

/// "No repetition": deeper than any ply.
const NO_REP: u32 = u32::MAX;

#[derive(Copy, Clone, Default)]
struct DfpnEntry {
    key: u64,
    pn: u32,
    dn: u32,
    /// For a proven node, plies within which the attacker wins.
    plies: u16,
    best_move: u16,
}

/// Table of proof and disproof numbers, keyed like the parent module's [`Tt`],
/// scope included. Reuse one across calls on the
/// same position to carry on where a budget ran out.
pub struct DfpnTt {
    entries: Vec<DfpnEntry>,
    mask: usize,
}

impl DfpnTt {
    #[must_use]
    pub fn new(bits: u32) -> Self {
        let size = 1usize << bits;
        Self {
            entries: vec![DfpnEntry::default(); size],
            mask: size - 1,
        }
    }

    pub fn clear(&mut self) {
        for e in &mut self.entries {
            *e = DfpnEntry::default();
        }
    }

    fn probe(&self, key: u64) -> Option<DfpnEntry> {
        let e = self.entries[(key as usize) & self.mask];
        (e.key == key && key != 0).then_some(e)
    }

    fn store(&mut self, key: u64, pn: u32, dn: u32, plies: u16, best_move: u16) {
        let idx = (key as usize) & self.mask;
        let existing = self.entries[idx];
        // A proof is final. Numbers from a later, shallower look at the same
        // position must not replace it.
        if existing.key == key && existing.pn == 0 && pn != 0 {
            return;
        }
        self.entries[idx] = DfpnEntry {
            key,
            pn,
            dn,
            plies,
            best_move,
        };
    }
}

/// What a df-pn search established.
#[derive(Clone, Debug)]
pub enum DfpnResult {
    /// The attacker has a forced road win. `plies` is an upper bound on its
    /// length (odd), and `first_move` begins one winning line. The parent
    /// module's table now holds the proof, so a search there limited to
    /// `plies` finds the shortest line.
    ///
    /// `pv` is the proof's own line, at most `plies` long and starting with
    /// `first_move`; it can stop short where the table has since lost a
    /// position.
    Proven {
        plies: u32,
        first_move: Move,
        pv: Vec<Move>,
    },
    /// The attacker has no forced road win, at any depth.
    Disproven,
    /// The budget ran out or the search was cancelled. The table keeps what
    /// was learned; calling again carries on.
    Aborted { reason: AbortReason },
}

#[derive(Copy, Clone)]
struct Child {
    mv: Move,
    pn: u32,
    dn: u32,
    /// Win length from the child, once proven.
    plies: u16,
    /// The shallowest ply a repetition behind this child's disproof points
    /// at, or [`NO_REP`].
    rep: u32,
}

#[derive(Copy, Clone)]
struct Ret {
    pn: u32,
    dn: u32,
    plies: u16,
    best_move: u16,
    rep: u32,
}

impl Ret {
    fn proven(plies: u16, best_move: u16) -> Self {
        Self {
            pn: 0,
            dn: INF,
            plies,
            best_move,
            rep: NO_REP,
        }
    }

    fn disproven(rep: u32) -> Self {
        Self {
            pn: INF,
            dn: 0,
            plies: 0,
            best_move: 0,
            rep,
        }
    }
}

struct Dfpn<'a, 'b, 'c> {
    /// For its road-in-1 memo, its node count and abort checks, and its
    /// table, which every proof is copied into.
    searcher: Searcher<'a, 'b>,
    dtt: &'c mut DfpnTt,
    /// Keys of the positions on the line being searched, root first.
    path: Vec<u64>,
    /// Whether a line was cut off at [`MAX_PLY`].
    capped: bool,
    /// Plies a win may take. [`MAX_PLY`] unless `bounded`.
    limit: usize,
    /// Whether `limit` is a bound the caller asked for. A line that reaches
    /// it then fails for good, and results are keyed by the plies left,
    /// since what holds with five plies to go need not hold with seven.
    bounded: bool,
}

/// The threshold to give the child picked ahead of `second`, the next best.
/// Nagai's is `second + 1`; the extra quarter keeps two near-equal children
/// from handing the search back and forth one node at a time.
#[inline]
fn past(second: u32) -> u32 {
    second.saturating_add(1 + second / 4)
}

impl Dfpn<'_, '_, '_> {
    /// The line the proof at `pos` follows: the attacker's proven move at
    /// each of their turns, and the reply that holds out longest at each of
    /// the defender's.
    fn proof_line(&mut self, pos: &Position, first: Move, max_len: usize) -> Vec<Move> {
        let attacker = self.searcher.attacker;
        let mut pv = vec![first];
        let mut cur = pos.apply_move(first);
        while pv.len() < max_len && !cur.has_road(attacker) && !cur.has_road(attacker.flip()) {
            let stored = match self.dtt.probe(self.key(&cur, pv.len())) {
                Some(e) if e.pn == 0 => Move::from_raw(e.best_move),
                _ => None,
            };
            // The position before the road is settled on the spot and never
            // stored, so the last move is found here.
            let next = match stored {
                Some(mv) => Some(mv),
                None if cur.stm() == attacker => self.searcher.road_in_1_move(&cur),
                None => None,
            };
            match next {
                Some(mv) if cur.is_legal(mv) => {
                    pv.push(mv);
                    cur = cur.apply_move(mv);
                }
                _ => break,
            }
        }
        pv
    }

    #[inline]
    fn key(&self, pos: &Position, ply: usize) -> u64 {
        let key = pos.key() ^ namespace_key_mask(self.searcher.attacker, self.searcher.scope);
        if self.bounded {
            let left = self.limit.saturating_sub(ply) as u64 + 1;
            key ^ left.wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(23)
        } else {
            key
        }
    }

    /// Record a result for `pos`. A proof also goes into the parent module's
    /// table; a disproof that leans on a position above `ply` is not stored.
    fn settle(&mut self, pos: &Position, ply: usize, ret: Ret) -> Ret {
        let key = self.key(pos, ply);
        if ret.pn == 0 {
            self.dtt.store(key, 0, INF, ret.plies, ret.best_move);
            let full_key = self.searcher.tt_key(pos);
            self.searcher
                .tt
                .store_win(full_key, u32::from(ret.plies), ret.best_move);
            return ret;
        }
        if ret.dn == 0 {
            if self.capped {
                return ret;
            }
            if ret.rep >= ply as u32 {
                // Any repetition was of this position or one below it, so
                // the disproof holds however this position is reached.
                self.dtt.store(key, INF, 0, 0, 0);
                return Ret::disproven(NO_REP);
            }
            return ret;
        }
        self.dtt.store(key, ret.pn, ret.dn, 0, 0);
        ret
    }

    /// The children of `pos` still to be searched, or the result when the
    /// position is settled by what its moves do on the spot.
    ///
    /// For an AND node the second value is the longest win among the replies
    /// already known to lose, and the reply it follows.
    fn expand(
        &mut self,
        pos: &Position,
        is_or: bool,
        ply: usize,
    ) -> Result<(Vec<Child>, (u16, u16)), Ret> {
        let attacker = self.searcher.attacker;
        let defender = attacker.flip();

        // The side to move completing their own road ends it, and the mover
        // wins even where the move also completes the other side's.
        if let Some(mv) = self.searcher.road_in_1_move(pos) {
            return Err(if is_or {
                Ret::proven(1, mv.raw())
            } else {
                Ret::disproven(NO_REP)
            });
        }

        let mut moves = Vec::with_capacity(64);
        generate_moves(&mut moves, pos);
        if is_or {
            order_attacker_moves(pos, &mut moves, attacker);
        } else {
            order_defender_moves(pos, &mut moves, attacker);
        }

        // Whether the attacker is threatening a road here. Only then can a
        // reply lose by leaving one, so only then is each reply asked.
        let threat_move = if is_or {
            None
        } else {
            self.searcher.road_in_1_move(&pos.apply_nullmove())
        };
        let threat = threat_move.is_some();

        let mut children = Vec::with_capacity(moves.len());
        // Plies a reply already known to lose holds out for, after it.
        let mut lost: Option<(u16, u16)> = None;
        let mut lose = |plies: u16, mv: Move| {
            if lost.is_none_or(|(longest, _)| plies > longest) {
                lost = Some((plies, mv.raw()));
            }
        };

        for &mv in &moves {
            let next = pos.apply_move(mv);

            if is_or {
                // A spread that hands the defender a road, or a move that
                // ends the game on flats, wins nothing.
                if mv.is_spread() && next.has_road(defender) {
                    continue;
                }
                if !matches!(next.count_flats(), FlatCountOutcome::None) {
                    continue;
                }
                // Tak-chain scope: only moves that leave a road threat. A
                // move that completes the road was settled above.
                if self.searcher.restricted() && !self.searcher.attacker_threatens_road(&next) {
                    continue;
                }
            } else {
                if next.has_road(defender) {
                    return Err(Ret::disproven(NO_REP));
                }
                if next.has_road(attacker) {
                    lose(0, mv);
                    continue;
                }
                // Ending the game on flats is an escape unless the defender
                // loses the count: see `Searcher::search_defender`.
                match next.count_flats() {
                    FlatCountOutcome::None => {}
                    FlatCountOutcome::Win(p) if p == attacker => {
                        lose(0, mv);
                        continue;
                    }
                    _ => return Err(Ret::disproven(NO_REP)),
                }
            }

            let next_key = next.key();
            if let Some(index) = self.path.iter().position(|&k| k == next_key) {
                // Back at a position on this line: no win this way.
                let rep = index as u32;
                if !is_or {
                    return Err(Ret::disproven(rep));
                }
                children.push(Child {
                    mv,
                    pn: INF,
                    dn: 0,
                    plies: 0,
                    rep,
                });
                continue;
            }

            let stored = self.dtt.probe(self.key(&next, ply + 1));
            let (pn, dn, plies) = match stored {
                Some(e) => (e.pn, e.dn, e.plies),
                // A reply that leaves the attacker a road to complete loses
                // at once. Asking here is what makes an AND node's proof
                // number count its real defences, which is what steers the
                // search toward forcing lines.
                None if threat
                    && self
                        .searcher
                        .road_in_1_after_reply(&next, threat_move)
                        .is_some() =>
                {
                    (0, INF, 1)
                }
                // An unsearched position costs more to prove the deeper it
                // is. Without this the search follows long forcing lines far
                // past the win: on seven known quiet tinues it cut the nodes
                // searched by 1.2 to 20 times, and brought the bound on the
                // win's length from as much as 55 plies to within 2 of it.
                None => {
                    let quiet = is_or
                        && self.bounded
                        && !self.searcher.restricted()
                        && !self.searcher.attacker_threatens_road(&next);
                    (1 + ply as u32 + if quiet { QUIET_COST } else { 0 }, 1, 0)
                }
            };

            if !is_or {
                if dn == 0 {
                    return Err(Ret::disproven(NO_REP));
                }
                if pn == 0 {
                    lose(plies, mv);
                    continue;
                }
            } else if pn == 0 {
                return Err(Ret::proven(plies + 1, mv.raw()));
            }

            children.push(Child {
                mv,
                pn,
                dn,
                plies,
                rep: NO_REP,
            });
        }

        if children.is_empty() {
            return Err(match (is_or, lost) {
                // Every reply loses.
                (false, Some((plies, mv))) => Ret::proven(plies + 1, mv),
                // No move wins, or the defender has no move at all.
                _ => Ret::disproven(NO_REP),
            });
        }
        Ok((children, lost.unwrap_or((0, 0))))
    }

    /// Search `pos` until it is settled or one of its numbers reaches its
    /// threshold.
    fn mid(&mut self, pos: &Position, ply: usize, th_pn: u32, th_dn: u32) -> Ret {
        if self.searcher.check_abort() {
            return Ret {
                pn: 1,
                dn: 1,
                plies: 0,
                best_move: 0,
                rep: NO_REP,
            };
        }
        if self.bounded && ply >= self.limit {
            // Out of plies: no win this way within the bound asked for.
            return Ret::disproven(NO_REP);
        }
        if ply >= MAX_PLY {
            // "This line is too long" is about the line, not the position.
            // From here on no disproof is stored, and the search as a whole
            // can no longer report one.
            self.capped = true;
            return Ret::disproven(0);
        }
        self.searcher.bump_nodes();

        let is_or = pos.stm() == self.searcher.attacker;
        let (mut children, lost) = match self.expand(pos, is_or, ply) {
            Ok(expanded) => expanded,
            Err(ret) => return self.settle(pos, ply, ret),
        };

        self.path.push(pos.key());
        let ret = loop {
            // This node's numbers, and its best and second-best children by
            // the number that picks: `pn` at an OR node, `dn` at an AND node.
            let mut sum: u32 = 0;
            let mut best = 0;
            let mut best_n = INF;
            let mut second_n = INF;
            for (i, c) in children.iter().enumerate() {
                let (pick, add) = if is_or { (c.pn, c.dn) } else { (c.dn, c.pn) };
                sum = sum.saturating_add(add);
                if pick < best_n {
                    second_n = best_n;
                    best_n = pick;
                    best = i;
                } else if pick < second_n {
                    second_n = pick;
                }
            }
            let (pn, dn) = if is_or { (best_n, sum) } else { (sum, best_n) };

            if pn == 0 {
                // OR: the best child is proven. AND: every child is.
                break if is_or {
                    let c = children[best];
                    Ret::proven(c.plies + 1, c.mv.raw())
                } else {
                    // The reply that holds out longest; `lost` has no move
                    // when no reply was known to lose on the spot.
                    let mut longest = lost;
                    for c in &children {
                        if longest.1 == 0 || c.plies > longest.0 {
                            longest = (c.plies, c.mv.raw());
                        }
                    }
                    Ret::proven(longest.0 + 1, longest.1)
                };
            }
            if dn == 0 {
                // OR: every child is disproven, so the disproof leans on
                // whatever any of them leans on. AND: one disproven child is
                // enough, so take the one that leans on the least.
                let rep = if is_or {
                    children.iter().map(|c| c.rep).min().unwrap_or(NO_REP)
                } else {
                    children
                        .iter()
                        .filter(|c| c.dn == 0)
                        .map(|c| c.rep)
                        .max()
                        .unwrap_or(NO_REP)
                };
                break Ret::disproven(rep);
            }
            if pn >= th_pn || dn >= th_dn {
                break Ret {
                    pn,
                    dn,
                    plies: 0,
                    best_move: 0,
                    rep: NO_REP,
                };
            }

            // Stay in the best child until it stops being the best, or until
            // it has used up this node's own allowance.
            let c = children[best];
            let (c_th_pn, c_th_dn) = if is_or {
                let rest = dn - c.dn;
                (
                    th_pn.min(past(second_n)),
                    if th_dn == INF { INF } else { th_dn - rest },
                )
            } else {
                let rest = pn - c.pn;
                (
                    if th_pn == INF { INF } else { th_pn - rest },
                    th_dn.min(past(second_n)),
                )
            };

            let next = pos.apply_move(c.mv);
            let r = self.mid(&next, ply + 1, c_th_pn, c_th_dn);
            if self.searcher.aborted {
                break r;
            }
            let child = &mut children[best];
            child.pn = r.pn;
            child.dn = r.dn;
            child.plies = r.plies;
            child.rep = r.rep;
        };
        self.path.pop();

        if self.searcher.aborted {
            return ret;
        }
        self.settle(pos, ply, ret)
    }
}

/// Search for a forced road win for the side to move at `pos` by df-pn, over
/// the moves `limits.scope` allows the attacker.
///
/// `limits.max_nodes` and `limits.cancel` bound it; `max_plies` is not used,
/// since this search has no depth limit. On [`DfpnResult::Proven`], `tt`
/// holds the proof under the same scope.
///
/// Over tak chains it reaches deep wins the iterative-deepening search
/// cannot: a 15-ply tak-chain tinue that search had not reached after 100
/// seconds is proven here in under 4,000 nodes.
pub fn solve_dfpn<'a>(
    pos: &Position,
    limits: &Limits<'a>,
    dtt: &mut DfpnTt,
    tt: &mut Tt,
) -> (DfpnResult, Stats) {
    solve_dfpn_within(pos, limits, None, dtt, tt)
}

/// [`solve_dfpn`] for a win of at most `within` plies, where given.
///
/// Ask it again with a bound two below each proof it returns to shorten a
/// win: every proof comes sooner than the ordinary search would reach that
/// depth, and the disproof that ends the descent shows the last one was the
/// shortest. `Disproven` then means only "none this short".
pub fn solve_dfpn_within<'a>(
    pos: &Position,
    limits: &Limits<'a>,
    within: Option<u32>,
    dtt: &mut DfpnTt,
    tt: &mut Tt,
) -> (DfpnResult, Stats) {
    let attacker = pos.stm();
    if pos.has_road(attacker) || pos.has_road(attacker.flip()) {
        return (DfpnResult::Disproven, Stats::default());
    }

    let mut search = Dfpn {
        searcher: Searcher::new(attacker, limits, tt),
        dtt,
        path: Vec::with_capacity(64),
        capped: false,
        limit: within.map_or(MAX_PLY, |plies| (plies as usize).min(MAX_PLY)),
        bounded: within.is_some(),
    };

    // What an earlier call already settled.
    let ret = match search.dtt.probe(search.key(pos, 0)) {
        Some(e) if e.pn == 0 => Ret::proven(e.plies, e.best_move),
        Some(e) if e.dn == 0 => Ret::disproven(NO_REP),
        _ => search.mid(pos, 0, INF, INF),
    };

    let nodes = search.searcher.nodes.load(Ordering::Relaxed);
    let stats = Stats {
        nodes,
        max_depth_reached: 0,
    };
    let result = if search.searcher.aborted {
        DfpnResult::Aborted {
            reason: if nodes >= limits.max_nodes {
                AbortReason::Nodes
            } else {
                AbortReason::Cancelled
            },
        }
    } else if ret.pn == 0 {
        match Move::from_raw(ret.best_move) {
            Some(first_move) => DfpnResult::Proven {
                plies: u32::from(ret.plies),
                first_move,
                pv: search.proof_line(pos, first_move, usize::from(ret.plies)),
            },
            // A proof with no move would be a bug; claim nothing.
            None => DfpnResult::Aborted {
                reason: AbortReason::Cancelled,
            },
        }
    } else if search.capped {
        // Short of a proof, with a line cut off for length: not a disproof.
        DfpnResult::Aborted {
            reason: AbortReason::Depth,
        }
    } else {
        DfpnResult::Disproven
    };
    (result, stats)
}
