//! Glue between the Slint window (`ui/board.slint`) and the Rust side:
//! [`Controller`] for the game, [`AiWorker`] for the computer.
//!
//! Threading: everything here runs on the GUI thread. The AI thread never
//! touches the window; when a search ends, its notify closure posts
//! `ai-finished` into the event loop (`upgrade_in_event_loop`), and that
//! handler collects the reply with the non-blocking `try_reply`.

use crate::ai_worker::{AiWorker, RequestId};
use crate::controller::{Controller, SquareView};
use crate::save::SAVE_DIR;
use chess_core::ai::{MATE, SearchInfo};
use chess_core::{Color, Piece, PieceKind};
use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

slint::include_modules!();

/// GUI-thread state shared by all callbacks.
struct State {
    ctl: Controller,
    worker: AiWorker,
    /// Id of the search whose reply we are waiting for; other replies are stale.
    pending: Option<RequestId>,
    /// FEN of the position the "Computer played …" line describes.
    ai_note_fen: Option<String>,
    squares: Rc<VecModel<SquareData>>,
    moves: Rc<VecModel<SharedString>>,
}

type Shared = Rc<RefCell<State>>;

impl State {
    /// Starts or cancels the computer's search to match the controller.
    fn sync_ai(&mut self) {
        if !self.ctl.thinking() && self.pending.take().is_some() {
            // The game changed under the search (undo, new game, AI off...).
            self.worker.stop();
        }
        if self.pending.is_none()
            && let Some(position) = self.ctl.computer_to_move()
        {
            self.pending = Some(self.worker.start(position, self.ctl.depth()));
            self.ctl.set_thinking(true);
        }
    }

    /// Collects finished searches; plays the move if it answers the latest request.
    fn collect_ai_replies(&mut self) -> Option<SearchInfo> {
        let mut played = None;
        while let Some(reply) = self.worker.try_reply() {
            if Some(reply.id) == self.pending {
                self.pending = None;
                self.ctl.play_computer_move(reply.info.best_move);
                played = Some(reply.info);
            }
        }
        played
    }
}

/// Opens the window and runs the event loop until it is closed.
pub fn run() -> Result<(), slint::PlatformError> {
    let ui = MainWindow::new()?;

    let weak = ui.as_weak();
    let worker = AiWorker::spawn_with_notify(move || {
        // Runs on the AI thread: only schedule work on the GUI thread.
        let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_ai_finished());
    });

    let state: Shared = Rc::new(RefCell::new(State {
        ctl: Controller::default(),
        worker,
        pending: None,
        ai_note_fen: None,
        squares: Rc::new(VecModel::default()),
        moves: Rc::new(VecModel::default()),
    }));
    {
        let st = state.borrow();
        ui.set_squares(ModelRc::from(Rc::clone(&st.squares)));
        ui.set_moves(ModelRc::from(Rc::clone(&st.moves)));
        refresh(&ui, &st);
    }

    ui.on_new_game(action(&ui, &state, Controller::new_game));
    ui.on_undo(action(&ui, &state, Controller::undo));
    ui.on_flip(action(&ui, &state, Controller::flip));
    ui.on_save(with_name(&ui, &state, Controller::save));
    ui.on_load(with_name(&ui, &state, Controller::load));

    let (w, s) = (ui.as_weak(), Rc::clone(&state));
    ui.on_square_clicked(move |index| {
        let square = u8::try_from(index).ok().and_then(|i| i.try_into().ok());
        if let (Some(ui), Some(square)) = (w.upgrade(), square) {
            update(&ui, &s, |ctl| ctl.click(square));
        }
    });

    let (w, s) = (ui.as_weak(), Rc::clone(&state));
    ui.on_promote(move |letter| {
        let Some(ui) = w.upgrade() else { return };
        let kind = letter
            .chars()
            .next()
            .and_then(|c| PieceKind::try_from(c).ok());
        update(&ui, &s, |ctl| match kind {
            Some(kind) => ctl.promote(kind),
            None => ctl.cancel_promotion(),
        });
    });

    let (w, s) = (ui.as_weak(), Rc::clone(&state));
    ui.on_vs_ai_toggled(move |on| {
        if let Some(ui) = w.upgrade() {
            update(&ui, &s, |ctl| ctl.set_vs_computer(on));
        }
    });

    let s = Rc::clone(&state);
    ui.on_depth_changed(move |depth| {
        let depth = u8::try_from(depth).unwrap_or(u8::MAX);
        if let Ok(mut st) = s.try_borrow_mut() {
            st.ctl.set_depth(depth);
        }
    });

    let (w, s) = (ui.as_weak(), Rc::clone(&state));
    ui.on_ai_finished(move || {
        let (Some(ui), Ok(mut st)) = (w.upgrade(), s.try_borrow_mut()) else {
            return;
        };
        if let Some(info) = st.collect_ai_replies() {
            ui.set_ai_info(describe_search("Computer played", &info).into());
            st.ai_note_fen = Some(st.ctl.fen());
        }
        st.sync_ai();
        refresh(&ui, &st);
    });

    // While the computer thinks, show its progress (read from the shared Mutex).
    let progress_timer = Timer::default();
    let (w, s) = (ui.as_weak(), Rc::clone(&state));
    progress_timer.start(TimerMode::Repeated, Duration::from_millis(150), move || {
        let (Some(ui), Ok(st)) = (w.upgrade(), s.try_borrow()) else {
            return;
        };
        if st.pending.is_some()
            && let Some(info) = st.worker.progress()
        {
            ui.set_ai_info(describe_search("Thinking", &info).into());
        }
    });

    ui.run()
}

/// Wraps a controller method as a no-argument Slint callback that also
/// refreshes the window afterwards (a higher-order function over actions).
fn action(ui: &MainWindow, state: &Shared, act: fn(&mut Controller)) -> impl Fn() + 'static {
    let (weak, state) = (ui.as_weak(), Rc::clone(state));
    move || {
        if let Some(ui) = weak.upgrade() {
            update(&ui, &state, act);
        }
    }
}

/// Like [`action`], for Save/Load which also need the directory and the name field.
fn with_name(
    ui: &MainWindow,
    state: &Shared,
    act: fn(&mut Controller, &Path, &str),
) -> impl Fn() + 'static {
    let (weak, state) = (ui.as_weak(), Rc::clone(state));
    move || {
        if let Some(ui) = weak.upgrade() {
            let name = ui.get_save_name();
            update(&ui, &state, |ctl| {
                act(ctl, Path::new(SAVE_DIR), name.trim())
            });
        }
    }
}

/// Runs `f` on the controller, starts/stops the AI as needed, and redraws.
fn update(ui: &MainWindow, state: &Shared, f: impl FnOnce(&mut Controller)) {
    let Ok(mut st) = state.try_borrow_mut() else {
        return; // re-entrant callback: ignore rather than panic
    };
    f(&mut st.ctl);
    st.sync_ai();
    let fen = st.ctl.fen();
    if st.pending.is_none() && st.ai_note_fen.as_ref() != Some(&fen) {
        // The position changed since the computer's last move: its info is stale.
        st.ai_note_fen = None;
        ui.set_ai_info(SharedString::new());
    }
    refresh(ui, &st);
}

/// Copies the controller's state into the window's properties and models.
fn refresh(ui: &MainWindow, st: &State) {
    let squares: Vec<SquareData> = st.ctl.squares().iter().map(square_data).collect();
    st.squares.set_vec(squares);
    let moves: Vec<SharedString> = st.ctl.move_list().into_iter().map(Into::into).collect();
    st.moves.set_vec(moves);
    ui.set_status(st.ctl.status().into());
    ui.set_promoting(st.ctl.promotion_pending());
    ui.set_thinking(st.ctl.thinking());
    ui.set_vs_ai(st.ctl.computer_side().is_some());
    ui.set_depth(f32::from(st.ctl.depth()));
}

/// Converts the Slint-free [`SquareView`] into the generated `SquareData` struct.
fn square_data(v: &SquareView) -> SquareData {
    // U+FE0E asks for the text (not emoji) form of the glyph.
    let glyph = |p: Piece| SharedString::from(format!("{}\u{FE0E}", p.to_unicode()));
    let label = |c: Option<char>| c.map(String::from).unwrap_or_default().into();
    let white = v.piece.is_some_and(|p| p.color == Color::White);
    SquareData {
        index: i32::from(u8::from(v.square)),
        row: i32::from(v.row),
        col: i32::from(v.col),
        glyph: v
            .piece
            .map(|p| glyph(Piece::new(Color::Black, p.kind)))
            .unwrap_or_default(),
        outline: v
            .piece
            .filter(|_| white)
            .map(|p| glyph(Piece::new(Color::White, p.kind)))
            .unwrap_or_default(),
        white_piece: white,
        light: v.light,
        selected: v.selected,
        target: v.target,
        last_move: v.last_move,
        check: v.check,
        file_label: label(v.file_label),
        rank_label: label(v.rank_label),
    }
}

/// "Thinking: depth 4, best e2e4 (+0.35), 12345 nodes".
fn describe_search(what: &str, info: &SearchInfo) -> String {
    let best = info
        .best_move
        .map_or_else(|| "—".to_string(), |m| m.to_string());
    let score = if info.is_mate_score() {
        let plies = MATE - info.score.abs();
        let sign = if info.score > 0 { "" } else { "-" };
        format!("{sign}M{}", (plies + 1) / 2)
    } else {
        format!("{:+.2}", f64::from(info.score) / 100.0)
    };
    format!(
        "{what}: {best} ({score}), depth {}, {} nodes",
        info.depth, info.nodes
    )
}
