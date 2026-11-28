//! Static evaluation: material plus piece-square tables.
//!
//! Tables are written with [`pst!`](crate::pst) from White's point of view
//! (rank 8 on top) and mirrored for Black. Values follow the well-known
//! "simplified evaluation function" by Tomasz Michniewski.

use crate::color::Color;
use crate::macros::Pst;
use crate::piece::{Piece, PieceKind};
use crate::position::Position;
use crate::square::Square;

/// Material value of a piece kind in centipawns (the king counts as 0).
#[must_use]
pub const fn piece_value(kind: PieceKind) -> i32 {
    match kind {
        PieceKind::Pawn => 100,
        PieceKind::Knight => 320,
        PieceKind::Bishop => 330,
        PieceKind::Rook => 500,
        PieceKind::Queen => 900,
        PieceKind::King => 0,
    }
}

#[rustfmt::skip]
const PAWN: Pst = pst![
    [  0,  0,  0,  0,  0,  0,  0,  0],
    [ 50, 50, 50, 50, 50, 50, 50, 50],
    [ 10, 10, 20, 30, 30, 20, 10, 10],
    [  5,  5, 10, 25, 25, 10,  5,  5],
    [  0,  0,  0, 20, 20,  0,  0,  0],
    [  5, -5,-10,  0,  0,-10, -5,  5],
    [  5, 10, 10,-20,-20, 10, 10,  5],
    [  0,  0,  0,  0,  0,  0,  0,  0],
];

#[rustfmt::skip]
const KNIGHT: Pst = pst![
    [-50,-40,-30,-30,-30,-30,-40,-50],
    [-40,-20,  0,  0,  0,  0,-20,-40],
    [-30,  0, 10, 15, 15, 10,  0,-30],
    [-30,  5, 15, 20, 20, 15,  5,-30],
    [-30,  0, 15, 20, 20, 15,  0,-30],
    [-30,  5, 10, 15, 15, 10,  5,-30],
    [-40,-20,  0,  5,  5,  0,-20,-40],
    [-50,-40,-30,-30,-30,-30,-40,-50],
];

#[rustfmt::skip]
const BISHOP: Pst = pst![
    [-20,-10,-10,-10,-10,-10,-10,-20],
    [-10,  0,  0,  0,  0,  0,  0,-10],
    [-10,  0,  5, 10, 10,  5,  0,-10],
    [-10,  5,  5, 10, 10,  5,  5,-10],
    [-10,  0, 10, 10, 10, 10,  0,-10],
    [-10, 10, 10, 10, 10, 10, 10,-10],
    [-10,  5,  0,  0,  0,  0,  5,-10],
    [-20,-10,-10,-10,-10,-10,-10,-20],
];

#[rustfmt::skip]
const ROOK: Pst = pst![
    [  0,  0,  0,  0,  0,  0,  0,  0],
    [  5, 10, 10, 10, 10, 10, 10,  5],
    [ -5,  0,  0,  0,  0,  0,  0, -5],
    [ -5,  0,  0,  0,  0,  0,  0, -5],
    [ -5,  0,  0,  0,  0,  0,  0, -5],
    [ -5,  0,  0,  0,  0,  0,  0, -5],
    [ -5,  0,  0,  0,  0,  0,  0, -5],
    [  0,  0,  0,  5,  5,  0,  0,  0],
];

#[rustfmt::skip]
const QUEEN: Pst = pst![
    [-20,-10,-10, -5, -5,-10,-10,-20],
    [-10,  0,  0,  0,  0,  0,  0,-10],
    [-10,  0,  5,  5,  5,  5,  0,-10],
    [ -5,  0,  5,  5,  5,  5,  0, -5],
    [  0,  0,  5,  5,  5,  5,  0, -5],
    [-10,  5,  5,  5,  5,  5,  0,-10],
    [-10,  0,  5,  0,  0,  0,  0,-10],
    [-20,-10,-10, -5, -5,-10,-10,-20],
];

#[rustfmt::skip]
const KING: Pst = pst![
    [-30,-40,-40,-50,-50,-40,-40,-30],
    [-30,-40,-40,-50,-50,-40,-40,-30],
    [-30,-40,-40,-50,-50,-40,-40,-30],
    [-30,-40,-40,-50,-50,-40,-40,-30],
    [-20,-30,-30,-40,-40,-30,-30,-20],
    [-10,-20,-20,-20,-20,-20,-20,-10],
    [ 20, 20,  0,  0,  0,  0, 20, 20],
    [ 20, 30, 10,  0,  0, 10, 30, 20],
];

/// The table for `kind`, always from White's point of view.
const fn table(kind: PieceKind) -> &'static Pst {
    match kind {
        PieceKind::Pawn => &PAWN,
        PieceKind::Knight => &KNIGHT,
        PieceKind::Bishop => &BISHOP,
        PieceKind::Rook => &ROOK,
        PieceKind::Queen => &QUEEN,
        PieceKind::King => &KING,
    }
}

/// Material plus square bonus for one piece, positive for its owner.
fn piece_score(sq: Square, piece: Piece) -> i32 {
    // Black reads the White table upside down (a8 for Black is a1 for White).
    let from_white = match piece.color {
        Color::White => sq,
        Color::Black => Square::at(sq.file(), 7 - sq.rank()),
    };
    piece_value(piece.kind) + i32::from(table(piece.kind)[from_white.index()])
}

/// Static score of `pos` in centipawns from the side to move's point of view
/// (positive = good for the player about to move), as negamax expects.
#[must_use]
pub fn evaluate(pos: &Position) -> i32 {
    let white: i32 = pos
        .board()
        .iter()
        .map(|(sq, piece)| match piece.color {
            Color::White => piece_score(sq, piece),
            Color::Black => -piece_score(sq, piece),
        })
        .sum();
    match pos.side_to_move() {
        Color::White => white,
        Color::Black => -white,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(fen: &str) -> Position {
        Position::try_from(fen).unwrap()
    }

    #[test]
    fn start_position_is_balanced() {
        assert_eq!(evaluate(&Position::startpos()), 0);
    }

    #[test]
    fn mirrored_positions_score_the_same_for_the_mover() {
        let white = pos("4k3/8/8/8/3N4/8/4P3/4K3 w - - 0 1");
        let black = pos("4k3/4p3/8/3n4/8/8/8/4K3 b - - 0 1");
        assert_eq!(evaluate(&white), evaluate(&black));
    }

    #[test]
    fn extra_queen_is_worth_about_nine_pawns() {
        let up_a_queen = pos("4k3/8/8/8/8/8/8/3QK3 w - - 0 1");
        assert!(evaluate(&up_a_queen) > 800);
        let same_from_black = pos("4k3/8/8/8/8/8/8/3QK3 b - - 0 1");
        assert!(evaluate(&same_from_black) < -800);
    }

    #[test]
    fn centralised_knight_beats_rim_knight() {
        let centre = pos("4k3/8/8/8/3N4/8/8/4K3 w - - 0 1");
        let rim = pos("4k3/8/8/8/N7/8/8/4K3 w - - 0 1");
        assert!(evaluate(&centre) > evaluate(&rim));
    }
}
