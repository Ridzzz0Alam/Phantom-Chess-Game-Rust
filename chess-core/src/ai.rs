//! Computer opponent: negamax with alpha-beta pruning, iterative deepening,
//! MVV-LVA move ordering and a captures-only quiescence search.
//!
//! The search can be interrupted from another thread through a shared
//! [`AtomicBool`]; it then returns the best move of the last *completed* depth.
//!
//! ```
//! use chess_core::{ai, Position};
//! use std::sync::atomic::AtomicBool;
//!
//! // Back-rank mate: Ra8#.
//! let pos = Position::try_from("6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1").unwrap();
//! let info = ai::search(&pos, 3, &AtomicBool::new(false));
//! assert_eq!(info.best_move.map(|m| m.to_string()).as_deref(), Some("a1a8"));
//! ```

mod eval;

pub use eval::{evaluate, piece_value};

use crate::mv::Move;
use crate::piece::PieceKind;
use crate::position::Position;
use std::sync::atomic::{AtomicBool, Ordering};

/// Score of "the side to move is checkmated right now". Mates found deeper in
/// the tree score slightly less, so the search prefers the fastest mate.
pub const MATE: i32 = 30_000;

/// Deepest search [`search`] will attempt, whatever `max_depth` says.
pub const MAX_DEPTH: u8 = 64;

/// What the search knows after its latest completed iteration.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SearchInfo {
    /// Last fully searched depth (0 = no iteration finished yet).
    pub depth: u8,
    /// Best move found so far; `None` only when there are no legal moves.
    pub best_move: Option<Move>,
    /// Score of `best_move` in centipawns, from the mover's point of view.
    pub score: i32,
    /// Positions visited so far, including quiescence nodes.
    pub nodes: u64,
}

impl SearchInfo {
    /// Whether `score` means a forced mate (for either side).
    #[must_use]
    pub fn is_mate_score(&self) -> bool {
        self.score.abs() >= MATE - i32::from(MAX_DEPTH) * 2
    }
}

/// Searches `pos` to at most `max_depth` plies and returns the best move.
///
/// Stops early, keeping the result of the last completed depth, as soon as
/// `stop` becomes `true`. Even if `stop` is already set, a legal move is
/// returned whenever one exists.
#[must_use]
pub fn search(pos: &Position, max_depth: u8, stop: &AtomicBool) -> SearchInfo {
    search_with(pos, max_depth, stop, |_| {})
}

/// Like [`search`], but calls `on_iteration` after every completed depth, for
/// example to publish progress to a UI. The callback runs *between*
/// iterations, never while the tree is being searched.
pub fn search_with<F>(
    pos: &Position,
    max_depth: u8,
    stop: &AtomicBool,
    mut on_iteration: F,
) -> SearchInfo
where
    F: FnMut(&SearchInfo),
{
    let mut searcher = Searcher {
        stop,
        nodes: 0,
        stopped: false,
    };
    let mut best = SearchInfo {
        best_move: pos.legal_moves().first().copied(),
        ..SearchInfo::default()
    };
    if best.best_move.is_none() {
        return best;
    }
    for depth in 1..=max_depth.clamp(1, MAX_DEPTH) {
        let found = searcher.root(pos, depth, best.best_move);
        if searcher.stopped {
            break;
        }
        if let Some((mv, score)) = found {
            best = SearchInfo {
                depth,
                best_move: Some(mv),
                score,
                nodes: searcher.nodes,
            };
            on_iteration(&best);
            if best.is_mate_score() {
                break;
            }
        }
    }
    best.nodes = searcher.nodes;
    best
}

/// Per-search state shared by the recursive functions.
struct Searcher<'a> {
    stop: &'a AtomicBool,
    nodes: u64,
    stopped: bool,
}

impl Searcher<'_> {
    /// Counts a node and polls the stop flag every 1024 nodes.
    fn visit(&mut self) -> bool {
        self.nodes += 1;
        if self.nodes.is_multiple_of(1024) && self.stop.load(Ordering::Relaxed) {
            self.stopped = true;
        }
        self.stopped
    }

    /// Searches every root move; `hint` (the previous depth's best) goes first.
    fn root(&mut self, pos: &Position, depth: u8, hint: Option<Move>) -> Option<(Move, i32)> {
        if self.stop.load(Ordering::Relaxed) {
            self.stopped = true;
            return None;
        }
        let mut moves = pos.pseudo_legal_moves();
        order_moves(pos, &mut moves);
        if let Some(pos_of_hint) = hint.and_then(|h| moves.iter().position(|&m| m == h)) {
            moves[..=pos_of_hint].rotate_right(1);
        }
        let mut alpha = -MATE - 1;
        let mut best = None;
        for mv in moves {
            let Some(child) = play(pos, mv) else { continue };
            let score = -self.negamax(&child, depth - 1, 1, -MATE - 1, -alpha);
            if self.stopped {
                return None;
            }
            if score > alpha {
                alpha = score;
                best = Some((mv, score));
            }
        }
        best
    }

    /// Negamax with fail-hard alpha-beta. `ply` is the distance from the root.
    fn negamax(&mut self, pos: &Position, depth: u8, ply: i32, mut alpha: i32, beta: i32) -> i32 {
        if self.visit() {
            return 0;
        }
        if pos.halfmove_clock() >= 100 || pos.is_insufficient_material() {
            return 0;
        }
        if depth == 0 {
            return self.quiesce(pos, alpha, beta);
        }
        let mut moves = pos.pseudo_legal_moves();
        order_moves(pos, &mut moves);
        let mut any_legal = false;
        for mv in moves {
            let Some(child) = play(pos, mv) else { continue };
            any_legal = true;
            let score = -self.negamax(&child, depth - 1, ply + 1, -beta, -alpha);
            if self.stopped {
                return 0;
            }
            if score >= beta {
                return beta;
            }
            alpha = alpha.max(score);
        }
        if any_legal {
            alpha
        } else if pos.in_check() {
            -MATE + ply
        } else {
            0
        }
    }

    /// Searches captures only until the position is quiet, so the horizon
    /// doesn't cut off in the middle of an exchange.
    fn quiesce(&mut self, pos: &Position, mut alpha: i32, beta: i32) -> i32 {
        if self.visit() {
            return 0;
        }
        let stand_pat = evaluate(pos);
        if stand_pat >= beta {
            return beta;
        }
        alpha = alpha.max(stand_pat);
        let mut moves = pos.pseudo_legal_moves();
        moves.retain(|&mv| is_tactical(pos, mv));
        order_moves(pos, &mut moves);
        for mv in moves {
            let Some(child) = play(pos, mv) else { continue };
            let score = -self.quiesce(&child, -beta, -alpha);
            if self.stopped {
                return 0;
            }
            if score >= beta {
                return beta;
            }
            alpha = alpha.max(score);
        }
        alpha
    }
}

/// Plays a pseudo-legal move, or returns `None` if it leaves the mover in check.
fn play(pos: &Position, mv: Move) -> Option<Position> {
    let mover = pos.side_to_move();
    let mut child = pos.clone();
    child.apply(mv);
    (!child.king_attacked(mover)).then_some(child)
}

/// Captures (en passant included) and promotions.
fn is_tactical(pos: &Position, mv: Move) -> bool {
    mv.promotion.is_some() || victim(pos, mv).is_some()
}

/// The kind of piece `mv` captures, if any.
fn victim(pos: &Position, mv: Move) -> Option<PieceKind> {
    match pos.piece_at(mv.to) {
        Some(piece) => Some(piece.kind),
        None => {
            let pawn_moves = pos
                .piece_at(mv.from)
                .is_some_and(|p| p.kind == PieceKind::Pawn);
            (pawn_moves && Some(mv.to) == pos.en_passant()).then_some(PieceKind::Pawn)
        }
    }
}

/// Sorts moves best-first: promotions and captures by MVV-LVA (most valuable
/// victim, then least valuable attacker), quiet moves last.
fn order_moves(pos: &Position, moves: &mut [Move]) {
    let priority = |mv: &Move| {
        let attacker = pos.piece_at(mv.from).map_or(0, |p| piece_value(p.kind));
        let capture = victim(pos, *mv).map_or(0, |v| 10 * piece_value(v) - attacker / 10 + 1);
        let promotion = mv.promotion.map_or(0, piece_value);
        capture + promotion
    };
    moves.sort_by_cached_key(|mv| std::cmp::Reverse(priority(mv)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::thread;
    use std::time::{Duration, Instant};

    fn pos(fen: &str) -> Position {
        Position::try_from(fen).unwrap()
    }

    fn best(fen: &str, depth: u8) -> String {
        let info = search(&pos(fen), depth, &AtomicBool::new(false));
        info.best_move.map(|m| m.to_string()).unwrap_or_default()
    }

    #[test]
    fn finds_back_rank_mate_in_one() {
        assert_eq!(best("6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1", 3), "a1a8");
    }

    #[test]
    fn finds_mate_in_one_for_black() {
        // Fool's mate: ...Qh4#.
        let fen = "rnbqkbnr/pppp1ppp/8/4p3/6P1/5P2/PPPPP2P/RNBQKBNR b KQkq - 0 2";
        assert_eq!(best(fen, 3), "d8h4");
    }

    #[test]
    fn mate_in_one_reports_a_mate_score() {
        let info = search(
            &pos("6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1"),
            4,
            &AtomicBool::new(false),
        );
        assert!(info.is_mate_score());
        assert_eq!(info.score, MATE - 1);
    }

    #[test]
    fn takes_a_free_queen() {
        assert_eq!(best("4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1", 3), "d1d5");
    }

    #[test]
    fn does_not_hang_the_queen() {
        // Qxd5?? loses the queen to ...exd5; any other move keeps it.
        let fen = "4k3/8/4p3/3p4/8/8/8/3QK3 w - - 0 1";
        assert_ne!(best(fen, 3), "d1d5");
    }

    #[test]
    fn checkmated_position_has_no_best_move() {
        let fen = "rnb1kbnr/pppp1ppp/8/4p3/6Pq/5P2/PPPPP2P/RNBQKBNR w KQkq - 1 3";
        let info = search(&pos(fen), 3, &AtomicBool::new(false));
        assert_eq!(info.best_move, None);
    }

    #[test]
    fn already_stopped_search_still_returns_a_legal_move() {
        let p = Position::startpos();
        let info = search(&p, 5, &AtomicBool::new(true));
        let mv = info.best_move.unwrap();
        assert!(p.legal_moves().contains(&mv));
        assert_eq!(info.depth, 0);
    }

    #[test]
    fn search_returns_quickly_after_stop() {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let worker = thread::spawn(move || search(&Position::startpos(), MAX_DEPTH, &flag));
        thread::sleep(Duration::from_millis(100));
        let asked = Instant::now();
        stop.store(true, Ordering::Relaxed);
        let info = worker.join().unwrap();
        assert!(asked.elapsed() < Duration::from_millis(500));
        assert!(
            Position::startpos()
                .legal_moves()
                .contains(&info.best_move.unwrap())
        );
    }

    #[test]
    fn iteration_callback_sees_increasing_depths() {
        let mut depths = Vec::new();
        let _ = search_with(&Position::startpos(), 3, &AtomicBool::new(false), |info| {
            depths.push(info.depth);
        });
        assert_eq!(depths, vec![1, 2, 3]);
    }

    #[test]
    fn mvv_lva_puts_best_capture_first() {
        // The pawn on e4 can take a queen (d5) or a knight (f5).
        let p = pos("4k3/8/8/3q1n2/4P3/8/8/4K3 w - - 0 1");
        let mut moves = p.pseudo_legal_moves();
        order_moves(&p, &mut moves);
        assert_eq!(moves[0].to_string(), "e4d5");
        assert_eq!(moves[1].to_string(), "e4f5");
    }
}
