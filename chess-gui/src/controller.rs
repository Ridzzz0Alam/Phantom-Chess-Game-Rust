//! GUI game state, independent of Slint so it can be unit-tested.
//!
//! The game lives in an `Option<AnyGame>`: each move `take()`s it out, hands it
//! to [`AnyGame::play`] by value and puts back whatever comes back (the new
//! game on success, the unchanged one on error).

use crate::save;
use chess_core::{AnyGame, Color, Move, Piece, PieceKind, Position, Square};
use std::path::Path;

/// Default search depth for the computer.
pub const DEFAULT_DEPTH: u8 = 4;
/// Allowed range for the depth slider.
pub const DEPTH_RANGE: std::ops::RangeInclusive<u8> = 1..=6;

/// One board square as the view draws it, in display order (top-left first).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SquareView {
    /// The square this cell shows.
    pub square: Square,
    /// Display row (0 = top) and column (0 = left).
    pub row: u8,
    /// See `row`.
    pub col: u8,
    /// Piece standing here, if any.
    pub piece: Option<Piece>,
    /// Light or dark square.
    pub light: bool,
    /// The selected piece stands here.
    pub selected: bool,
    /// The selected piece may move here.
    pub target: bool,
    /// The last move started or ended here.
    pub last_move: bool,
    /// A king in check stands here.
    pub check: bool,
    /// File letter drawn in the bottom row, rank digit drawn in the left column.
    pub file_label: Option<char>,
    /// See `file_label`.
    pub rank_label: Option<char>,
}

/// Everything the GUI needs to know about the game, minus Slint.
#[derive(Debug)]
pub struct Controller {
    game: Option<AnyGame>,
    undo: Vec<AnyGame>,
    selected: Option<Square>,
    promotion: Option<(Square, Square)>,
    flipped: bool,
    computer: Option<Color>,
    depth: u8,
    thinking: bool,
    status: String,
}

impl Default for Controller {
    fn default() -> Controller {
        Controller::with_game(AnyGame::new())
    }
}

impl Controller {
    /// A controller showing `game`.
    pub fn with_game(game: AnyGame) -> Controller {
        let mut c = Controller {
            game: Some(game),
            undo: Vec::new(),
            selected: None,
            promotion: None,
            flipped: false,
            computer: None,
            depth: DEFAULT_DEPTH,
            thinking: false,
            status: String::new(),
        };
        c.describe_turn();
        c
    }

    /// The current game (always `Some` except in the middle of a move).
    #[cfg(test)]
    pub fn game(&self) -> Option<&AnyGame> {
        self.game.as_ref()
    }

    /// FEN of the current position (empty only in the middle of a move).
    pub fn fen(&self) -> String {
        self.game.as_ref().map(AnyGame::to_fen).unwrap_or_default()
    }

    /// Status-bar text.
    pub fn status(&self) -> &str {
        &self.status
    }

    /// Whether a promotion piece is being chosen.
    pub fn promotion_pending(&self) -> bool {
        self.promotion.is_some()
    }

    /// The side the computer plays, if enabled.
    pub fn computer_side(&self) -> Option<Color> {
        self.computer
    }

    /// Search depth for the computer.
    pub fn depth(&self) -> u8 {
        self.depth
    }

    /// Whether the computer is searching right now.
    pub fn thinking(&self) -> bool {
        self.thinking
    }

    /// Handles a click on `sq`: select a piece, move it, or explain why not.
    pub fn click(&mut self, sq: Square) {
        if self.thinking {
            return self.status = "The computer is thinking…".into();
        }
        if self.promotion.is_some() {
            return self.status = "Choose a promotion piece first".into();
        }
        let Some(game) = &self.game else { return };
        let Some(side) = game.side_to_move() else {
            return self.describe_turn();
        };
        if self.computer == Some(side) {
            return self.status = "It's the computer's move".into();
        }
        let own_piece = game
            .position()
            .piece_at(sq)
            .is_some_and(|p| p.color == side);
        match self.selected {
            Some(from) if from == sq => self.selected = None,
            _ if own_piece => self.selected = Some(sq),
            Some(from) => {
                let to_here: Vec<Move> = game
                    .legal_moves_from(from)
                    .into_iter()
                    .filter(|m| m.to == sq)
                    .collect();
                if to_here.iter().any(|m| m.promotion.is_some()) {
                    self.promotion = Some((from, sq));
                    self.status = "Promote to: queen, rook, bishop or knight?".into();
                } else {
                    // Illegal moves go through `play` too, so the engine explains them.
                    self.play(Move::new(from, sq));
                }
            }
            None => {
                self.status = match game.position().piece_at(sq) {
                    Some(_) => format!("That's not your piece: {side} to move"),
                    None => format!("No piece on {sq}"),
                }
            }
        }
    }

    /// Finishes the pending promotion with `kind`.
    pub fn promote(&mut self, kind: PieceKind) {
        if let Some((from, to)) = self.promotion.take() {
            self.play(Move::with_promotion(from, to, kind));
        }
    }

    /// Abandons the pending promotion.
    pub fn cancel_promotion(&mut self) {
        self.promotion = None;
        self.selected = None;
        self.describe_turn();
    }

    /// Plays `mv` for the side to move, keeping the old game for undo.
    fn play(&mut self, mv: Move) {
        self.selected = None;
        let Some(game) = self.game.take() else { return };
        let mover = game.side_to_move();
        let snapshot = game.clone();
        match game.play(mv) {
            Ok(next) => {
                self.game = Some(next);
                self.undo.push(snapshot);
                self.describe_move(mover, mv);
            }
            Err((unchanged, err)) => {
                self.game = Some(unchanged);
                self.status = format!("{mv}: {err}");
            }
        }
    }

    /// The position the computer should search, if it is its turn.
    pub fn computer_to_move(&self) -> Option<Position> {
        let game = self.game.as_ref()?;
        let side = game.side_to_move()?;
        (self.computer == Some(side) && self.promotion.is_none()).then(|| game.position().clone())
    }

    /// Marks the computer as searching (or not) and updates the status.
    pub fn set_thinking(&mut self, thinking: bool) {
        self.thinking = thinking;
        if thinking {
            self.selected = None;
            self.status = "The computer is thinking…".into();
        }
    }

    /// Plays the computer's chosen move (ignored unless it is the computer's turn).
    pub fn play_computer_move(&mut self, mv: Option<Move>) {
        self.thinking = false;
        match mv {
            Some(mv) if self.computer_to_move().is_some() => self.play(mv),
            _ => self.describe_turn(),
        }
    }

    /// Takes back the last move; against the computer, takes back the
    /// computer's reply too so it is the human's turn again.
    pub fn undo(&mut self) {
        self.thinking = false;
        self.clear_selection();
        let Some(previous) = self.undo.pop() else {
            return self.status = "Nothing to undo".into();
        };
        self.game = Some(previous);
        let computer_to_move = self.computer.is_some()
            && self.game.as_ref().and_then(AnyGame::side_to_move) == self.computer;
        if computer_to_move && let Some(earlier) = self.undo.pop() {
            self.game = Some(earlier);
        }
        self.describe_turn();
    }

    /// Starts a new game (undoable).
    pub fn new_game(&mut self) {
        self.replace_game(AnyGame::new(), "New game");
    }

    /// Turns the board around.
    pub fn flip(&mut self) {
        self.flipped = !self.flipped;
    }

    /// Turns the computer on (it plays the side at the top of the board) or off.
    pub fn set_vs_computer(&mut self, on: bool) {
        self.thinking = false;
        self.clear_selection();
        self.computer = on.then_some(if self.flipped {
            Color::White
        } else {
            Color::Black
        });
        self.describe_turn();
    }

    /// Sets the computer's search depth, clamped to [`DEPTH_RANGE`].
    pub fn set_depth(&mut self, depth: u8) {
        self.depth = depth.clamp(*DEPTH_RANGE.start(), *DEPTH_RANGE.end());
    }

    /// Saves the current position as `<dir>/<name>.fen`.
    pub fn save(&mut self, dir: &Path, name: &str) {
        let result = match &self.game {
            Some(game) => save::save_to(dir, name, game),
            None => return,
        };
        self.status = match result {
            Ok(path) => format!("Saved to {}", path.display()),
            Err(e) => e.to_string(),
        };
    }

    /// Loads `<dir>/<name>.fen` (undoable).
    pub fn load(&mut self, dir: &Path, name: &str) {
        match save::load_from(dir, name) {
            Ok(game) => self.replace_game(game, &format!("Loaded {name}")),
            Err(e) => self.status = e.to_string(),
        }
    }

    fn replace_game(&mut self, game: AnyGame, note: &str) {
        self.thinking = false;
        self.clear_selection();
        if let Some(old) = self.game.replace(game) {
            self.undo.push(old);
        }
        self.describe_turn();
        self.status = format!("{note}. {}", self.status);
    }

    fn clear_selection(&mut self) {
        self.selected = None;
        self.promotion = None;
    }

    fn describe_move(&mut self, mover: Option<Color>, mv: Move) {
        let who = mover.map_or_else(String::new, |c| format!("{c} played {mv}. "));
        self.describe_turn();
        self.status = format!("{who}{}", self.status);
    }

    fn describe_turn(&mut self) {
        let Some(game) = &self.game else { return };
        self.status = match (game.result(), game.side_to_move()) {
            (Some(result), _) => result.to_string(),
            (None, Some(side)) => {
                let who = if self.computer == Some(side) {
                    format!("{side} (computer)")
                } else {
                    side.to_string()
                };
                let check = if game.position().in_check() {
                    " Check!"
                } else {
                    ""
                };
                format!("{who} to move.{check}")
            }
            (None, None) => String::new(),
        };
    }

    /// The 64 squares in display order (respects `flipped`).
    pub fn squares(&self) -> Vec<SquareView> {
        let Some(game) = &self.game else {
            return Vec::new();
        };
        let pos = game.position();
        let targets: Vec<Square> = self
            .selected
            .map(|from| game.legal_moves_from(from).iter().map(|m| m.to).collect())
            .unwrap_or_default();
        let last = game.history().last().copied();
        let checked_king = pos
            .in_check()
            .then(|| pos.board().find_king(pos.side_to_move()))
            .flatten();

        (0..8u8)
            .flat_map(|row| (0..8u8).map(move |col| (row, col)))
            .filter_map(|(row, col)| {
                let (file, rank) = if self.flipped {
                    (7 - col, row)
                } else {
                    (col, 7 - row)
                };
                let square = Square::new(file, rank)?;
                Some(SquareView {
                    square,
                    row,
                    col,
                    piece: pos.piece_at(square),
                    light: (file + rank) % 2 == 1,
                    selected: self.selected == Some(square),
                    target: targets.contains(&square),
                    last_move: last.is_some_and(|m| m.from == square || m.to == square),
                    check: checked_king == Some(square),
                    file_label: (row == 7).then(|| char::from(b'a' + file)),
                    rank_label: (col == 0).then(|| char::from(b'1' + rank)),
                })
            })
            .collect()
    }

    /// Move list lines such as `"1. e2e4  e7e5"` (`"1. …  e7e5"` if Black moved first).
    pub fn move_list(&self) -> Vec<String> {
        let Some(game) = &self.game else {
            return Vec::new();
        };
        let history = game.history();
        let now = game.position().side_to_move();
        let first = if history.len().is_multiple_of(2) {
            now
        } else {
            now.opposite()
        };
        let mut cells: Vec<String> = Vec::with_capacity(history.len() + 1);
        if first == Color::Black {
            cells.push("…".into());
        }
        cells.extend(history.iter().map(Move::to_string));
        cells
            .chunks(2)
            .enumerate()
            .map(|(i, pair)| format!("{}. {}", i + 1, pair.join("  ")))
            .collect()
    }
}

#[cfg(test)]
#[path = "controller_tests.rs"]
mod tests;
