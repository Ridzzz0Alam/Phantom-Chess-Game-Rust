//! Unit tests for `controller.rs` (kept separate to keep that file short).

use super::*;
use chess_core::GameResult;

fn sq(s: &str) -> Square {
    Square::try_from(s).unwrap()
}

fn click_move(c: &mut Controller, from: &str, to: &str) {
    c.click(sq(from));
    c.click(sq(to));
}

fn fen_game(fen: &str) -> Controller {
    Controller::with_game(AnyGame::from_fen(fen).unwrap())
}

#[test]
fn click_selects_then_moves() {
    let mut c = Controller::default();
    c.click(sq("e2"));
    let views = c.squares();
    let view = |s: &str| views.iter().find(|v| v.square == sq(s)).unwrap();
    assert!(view("e2").selected);
    assert!(view("e3").target && view("e4").target);
    assert!(!view("e5").target);
    c.click(sq("e4"));
    assert_eq!(c.game().unwrap().history().len(), 1);
    assert!(c.status().starts_with("White played e2e4"));
}

#[test]
fn clicking_selected_piece_again_deselects() {
    let mut c = Controller::default();
    c.click(sq("g1"));
    c.click(sq("g1"));
    assert!(c.squares().iter().all(|v| !v.selected));
}

#[test]
fn clicking_another_own_piece_switches_selection() {
    let mut c = Controller::default();
    c.click(sq("g1"));
    c.click(sq("b1"));
    let selected: Vec<_> = c.squares().into_iter().filter(|v| v.selected).collect();
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].square, sq("b1"));
}

#[test]
fn illegal_move_keeps_game_and_explains() {
    let mut c = Controller::default();
    click_move(&mut c, "e2", "e5");
    assert!(c.game().unwrap().history().is_empty());
    assert!(c.status().starts_with("e2e5:"), "{}", c.status());
}

#[test]
fn opponent_piece_and_empty_square_are_rejected() {
    let mut c = Controller::default();
    c.click(sq("e7"));
    assert!(c.status().contains("not your piece"));
    c.click(sq("e4"));
    assert!(c.status().contains("No piece on e4"));
}

#[test]
fn promotion_waits_for_choice() {
    let mut c = fen_game("8/4P3/8/8/8/8/k7/4K3 w - - 0 1");
    click_move(&mut c, "e7", "e8");
    assert!(c.promotion_pending());
    assert!(c.game().unwrap().history().is_empty());
    c.click(sq("e1"));
    assert!(
        c.promotion_pending(),
        "board clicks are ignored while choosing"
    );
    c.promote(PieceKind::Knight);
    assert!(!c.promotion_pending());
    assert_eq!(c.game().unwrap().history()[0].to_string(), "e7e8n");
}

#[test]
fn cancelled_promotion_plays_nothing() {
    let mut c = fen_game("8/4P3/8/8/8/8/k7/4K3 w - - 0 1");
    click_move(&mut c, "e7", "e8");
    c.cancel_promotion();
    assert!(!c.promotion_pending());
    assert!(c.game().unwrap().history().is_empty());
}

#[test]
fn fools_mate_ends_game_and_highlights_king() {
    let mut c = Controller::default();
    for (from, to) in [("f2", "f3"), ("e7", "e5"), ("g2", "g4"), ("d8", "h4")] {
        click_move(&mut c, from, to);
    }
    assert!(matches!(
        c.game().unwrap().result(),
        Some(GameResult::BlackWins(_))
    ));
    let checked: Vec<_> = c.squares().into_iter().filter(|v| v.check).collect();
    assert_eq!(checked.len(), 1);
    assert_eq!(checked[0].square, sq("e1"));
    c.click(sq("e2"));
    assert!(c.status().contains("wins"), "{}", c.status());
}

#[test]
fn undo_takes_back_one_move() {
    let mut c = Controller::default();
    click_move(&mut c, "e2", "e4");
    c.undo();
    assert!(c.game().unwrap().history().is_empty());
    c.undo();
    assert_eq!(c.status(), "Nothing to undo");
}

#[test]
fn computer_plays_the_top_side() {
    let mut c = Controller::default();
    c.set_vs_computer(true);
    assert_eq!(c.computer_side(), Some(Color::Black));
    assert!(c.computer_to_move().is_none());
    click_move(&mut c, "e2", "e4");
    assert!(c.computer_to_move().is_some());

    c.set_thinking(true);
    c.click(sq("d2"));
    assert!(c.status().contains("thinking"));
    c.play_computer_move(Some("e7e5".try_into().unwrap()));
    assert!(!c.thinking());
    assert_eq!(c.game().unwrap().history().len(), 2);
    assert!(c.computer_to_move().is_none());
}

#[test]
fn flipped_board_gives_computer_white() {
    let mut c = Controller::default();
    c.flip();
    c.set_vs_computer(true);
    assert_eq!(c.computer_side(), Some(Color::White));
    assert!(c.computer_to_move().is_some());
}

#[test]
fn undo_against_computer_returns_to_human_turn() {
    let mut c = Controller::default();
    c.set_vs_computer(true);
    click_move(&mut c, "e2", "e4");
    c.play_computer_move(Some("e7e5".try_into().unwrap()));
    c.undo();
    assert!(c.game().unwrap().history().is_empty());
    assert!(c.computer_to_move().is_none());
}

#[test]
fn stale_computer_move_is_ignored_on_human_turn() {
    let mut c = Controller::default();
    c.set_vs_computer(true);
    c.play_computer_move(Some("e2e4".try_into().unwrap()));
    assert!(c.game().unwrap().history().is_empty());
}

#[test]
fn depth_is_clamped() {
    let mut c = Controller::default();
    c.set_depth(0);
    assert_eq!(c.depth(), 1);
    c.set_depth(99);
    assert_eq!(c.depth(), 6);
}

#[test]
fn squares_follow_flip() {
    let mut c = Controller::default();
    let first = |c: &Controller| c.squares()[0].clone();
    assert_eq!(first(&c).square, sq("a8"));
    assert_eq!(first(&c).rank_label, Some('8'));
    assert!(first(&c).light);
    c.flip();
    assert_eq!(first(&c).square, sq("h1"));
    let bottom_left = c.squares()[56].clone();
    assert_eq!(bottom_left.square, sq("h8"));
    assert_eq!(bottom_left.file_label, Some('h'));
}

#[test]
fn last_move_squares_are_marked() {
    let mut c = Controller::default();
    click_move(&mut c, "g1", "f3");
    let marked: Vec<_> = c
        .squares()
        .into_iter()
        .filter(|v| v.last_move)
        .map(|v| v.square)
        .collect();
    assert_eq!(marked.len(), 2);
    assert!(marked.contains(&sq("g1")) && marked.contains(&sq("f3")));
}

#[test]
fn move_list_pairs_moves() {
    let mut c = Controller::default();
    click_move(&mut c, "e2", "e4");
    click_move(&mut c, "e7", "e5");
    click_move(&mut c, "g1", "f3");
    assert_eq!(c.move_list(), vec!["1. e2e4  e7e5", "2. g1f3"]);
}

#[test]
fn move_list_when_black_moves_first() {
    let mut c = fen_game("4k3/8/8/8/8/8/4P3/4K3 b - - 0 1");
    click_move(&mut c, "e8", "d8");
    assert_eq!(c.move_list(), vec!["1. …  e8d8"]);
}

#[test]
fn save_and_load_round_trip_is_undoable() {
    let dir = std::env::temp_dir().join(format!("phantom-gui-ctl-{}", std::process::id()));
    let mut c = Controller::default();
    click_move(&mut c, "e2", "e4");
    c.save(&dir, "test");
    assert!(c.status().starts_with("Saved"), "{}", c.status());
    c.new_game();
    c.load(&dir, "test");
    assert!(c.status().starts_with("Loaded test"), "{}", c.status());
    let fen = c.game().unwrap().to_fen();
    assert!(fen.starts_with("rnbqkbnr/pppppppp/8/8/4P3"), "{fen}");
    c.undo();
    assert_eq!(c.game().unwrap().to_fen(), AnyGame::new().to_fen());
    c.load(&dir, "../evil");
    assert!(c.status().contains("bad save name"));
    let _ = std::fs::remove_dir_all(&dir);
}
