# phantom-chess

A complete chess game written in Rust, with a hand-written rules engine, a terminal UI, and a
graphical UI (Slint) where you can play against a computer opponent.

Its headline feature is **phantom-type turns**: whose turn it is is part of the *type*.
A `Game<WhiteToMove>` can only turn into a `Game<BlackToMove>` (or a finished game) and back again,
and playing a move *consumes* the old game. So code in which the same side moves twice does not compile.

![The Slint GUI in a game against the computer](docs/screenshots/gui-vs-computer.png)
<sub>The Slint GUI against the computer (depth 4). White's knight on b1 is selected; the dots mark its legal moves,
yellow marks the computer's last move.</sub>

The terminal UI plays the same engine in a terminal:

```text
┌ phantom-chess ───────────────────────────────────────────┐┌ Status ─────────────────────────┐
│8    ♜      ♞      ♝      ♛      ♚      ♝      ♞      ♜   ││Turn: Black                      │
│                                                          ││Move 2  (50-move clock 1)        │
│7    ♟      ♟      ♟      ♟             ♟      ♟      ♟   │└─────────────────────────────────┘
│                                                          │┌ Moves ──────────────────────────┐
│6    ·             ·                                      ││  1. e2e4  e7e5                  │
│                                                          ││  2. g1f3                        │
│5                                ♟                        ││                                 │
│                                                          ││                                 │
│4                                ♟                        ││                                 │
│                                                          ││                                 │
│3                                       ♞                 ││                                 │
│                                                          ││                                 │
│2    ♟      ♟      ♟      ♟             ♟      ♟      ♟   ││                                 │
│                                                          ││                                 │
│1    ♜      ♞      ♝      ♛      ♚      ♝             ♜   ││                                 │
│     a      b      c      d      e      f      g      h   ││                                 │
└──────────────────────────────────────────────────────────┘└─────────────────────────────────┘
arrows/hjkl move · Enter select · : type move · u undo · ? help · q quit
```
<sub>Text capture of the terminal UI (colours not shown). Black's knight on b8 is selected; the dots mark its legal moves.</sub>

## Contents
- [Quick start](#quick-start)
- [Controls](#controls)
- [Graphical UI](#graphical-ui)
- [Computer opponent](#computer-opponent)
- [The phantom-type design](#the-phantom-type-design)
- [Techniques used](#techniques-used)
- [Architecture](#architecture)
- [Rules implemented](#rules-implemented)
- [Testing](#testing)
- [Roadmap](#roadmap)

## Quick start

You need a stable Rust toolchain that supports **edition 2024** (`rustup update stable`).

```bash
cargo run -p chess-tui                      # terminal UI, from the starting position
cargo run -p chess-tui -- "<FEN>"           # or start from any position
cargo run --release -p chess-gui            # graphical UI (Slint); --release makes the AI much faster
cargo test --workspace                      # run the test suite
cargo doc -p chess-core --no-deps --open    # browse the engine's API docs
```

A terminal with true colour and Unicode support (e.g. Windows Terminal, iTerm2, most Linux terminals)
looks best. If the chess symbols render badly, press `g` to switch to letters.

The first build of `chess-gui` compiles Slint and takes a few minutes. The GUI draws pieces with the chess
symbols of the *Segoe UI Symbol* font (built into Windows); on other systems any font with chess symbols works.

## Controls

These are the terminal UI's keys; the GUI is driven with the mouse (see [Graphical UI](#graphical-ui)).

| Key | Action |
|---|---|
| `←↑↓→` / `h j k l` | Move the cursor |
| `Enter` / `Space` | Select a piece, then press again on a target square to move it |
| `Esc` | Cancel the selection or prompt |
| `:` | Type a move in coordinate notation (`e2e4`, promotion `e7e8q`), or `fen <FEN>` to load a position |
| `u` / `U` | Undo the last action / undo everything |
| `f` | Flip the board |
| `g` | Switch between chess symbols and letters |
| `n` | New game |
| `s` / `o` | Save the game to `saves/<name>.fen` / open (load) a save |
| `r` / `d` | Resign (side to move) / agree to a draw |
| `?` | Help screen (generated from the same key table that handles the keys) |
| `q` / `Ctrl-C` | Quit |

When a pawn reaches the last rank, a popup asks for the promotion piece (`q`, `r`, `b` or `n`).
Every rejected move or bad input is explained in the status bar, e.g. *"e2e5 is not a legal move"*,
*"the piece on e7 is not yours"*, *"invalid FEN board: expected 8 ranks, found 2"*. Nothing panics.

## Graphical UI

The GUI (`chess-gui`, Assignment 2) is written with [Slint](https://slint.dev).
- **Click** a piece to select it; dots mark empty target squares and rings mark captures. Click a target to move,
  the piece again to deselect, or another of your pieces to switch. Illegal clicks explain why in the status line.
- **Promotion** opens a chooser (Queen / Rook / Bishop / Knight / Cancel).
- **New, Undo, Flip**; **Save / Load** use the name in the text box and the same `saves/<name>.fen` files as the TUI.
- **Play vs computer**: the computer takes the side at the top of the board (Black, or White if flipped).
  The **depth** slider (1–6) sets how far it looks ahead. While it thinks, the panel shows its current
  depth, best move and node count; Undo takes back your move *and* its reply.
- Highlights: last move (yellow), selected piece (blue), king in check (red).

![Choosing a promotion piece](docs/screenshots/gui-promotion.png)

The GUI's game logic lives in a Slint-free [`Controller`](chess-gui/src/controller.rs) (unit-tested without a
window). It keeps the game as `Option<AnyGame>` and [`take()`s it into `play`](chess-gui/src/controller.rs#L179),
exactly like the TUI. [`bridge.rs`](chess-gui/src/bridge.rs) only copies the controller's state into Slint models
and turns clicks into controller calls.

## Computer opponent

[`chess_core::ai`](chess-core/src/ai.rs) is a classic small engine:
- **evaluation**: material plus piece-square tables written with [`pst!`](chess-core/src/ai/eval.rs#L27), mirrored for Black;
- **negamax with alpha-beta pruning** and **iterative deepening** (depth 1, 2, 3, … with the previous best move searched first);
- **MVV-LVA move ordering** (most valuable victim, least valuable attacker) and a captures-only
  **quiescence search**, so it doesn't stop counting in the middle of an exchange;
- mate scores prefer the fastest mate; the 50-move rule and insufficient material score as draws.

It runs on a **worker thread** ([`ai_worker.rs`](chess-gui/src/ai_worker.rs)) so the window never freezes:

```text
 GUI thread                                     AI thread
 ──────────                                     ─────────
 start(position, depth) ── request channel ──▶  while let Ok(req) = rx.recv() {
   (fresh Arc<AtomicBool> stop flag per request)    search_with(.., &req.stop, |info| publish(info))
 stop() sets that flag ────────────────────────▶    (flag checked every 1024 nodes)
 timer: progress() via try_lock ◀─ Arc<Mutex<SearchInfo>> ─ locked only to copy a finished depth
 ai-finished: try_reply() ◀────── reply channel ── send(reply); notify() → upgrade_in_event_loop
                                                }
```

- The GUI thread **never blocks** on the worker: sending is non-blocking, replies are read with `try_recv`, and
  progress is read with `try_lock` (skipped for one 150 ms tick if the worker is writing at that instant).
- The `Mutex` is **never held during the search**: the worker locks it only to copy in the result of a finished depth.
- Each request has its **own** stop flag, so starting a new search (after Undo, New, …) cancels the old one
  without racing to reset a shared flag. Replies carry a request id and stale ones are ignored.
- Dropping the worker sets the stop flag, closes the request channel (ending the `while let` loop) and joins the thread.

## The phantom-type design

```rust
pub enum WhiteToMove {}            // uninhabited marker types: they exist only at type level
pub enum BlackToMove {}

pub trait Side: sealed::Sealed {   // sealed: no third side can be added outside the crate
    const COLOR: Color;
    type Next: Side;               // WhiteToMove::Next = BlackToMove and vice versa
}

pub struct Game<S: Side> {
    position: Position,            // all fields private
    history: Vec<Move>,
    repetitions: HashMap<u64, u8>,
    _turn: PhantomData<S>,         // zero-sized; only carries the type parameter
}

impl<S: Side> Game<S> {
    pub fn play(self, mv: Move) -> Result<Played<S::Next>, (Self, MoveError)>;
}
```

- **`play` takes `self` by value.** After White moves, the `Game<WhiteToMove>` value is gone, and what
  you get back is a `Game<BlackToMove>`. Using the old value again is a compile error (`E0382`).
- **Illegal moves lose nothing.** On error the unchanged game is handed back together with the reason:
  `Err((game, MoveError::LeavesKingInCheck(mv)))`.
- **The typestate can't be bypassed.** The fields are private, the position is only reachable as `&Position`,
  and the only constructors are `Game::new()` (White to move), loading a FEN, and `play`.
- **`AnyGame` is the runtime boundary.** A UI doesn't know at compile time whose turn it is, so it stores
  `AnyGame { White(Game<WhiteToMove>), Black(Game<BlackToMove>), Over(FinishedGame) }`.
  The engine underneath is still typestate-checked: `AnyGame::play` just dispatches to `Game::play`.
  The TUI keeps it in an `Option<AnyGame>` and uses `take()` to move it into `play`.

Four doc tests prove that wrong code is rejected. Run them with `cargo test -p chess-core --doc`:

| Snippet | Fails with |
|---|---|
| `game.play(e4); game.play(d4);` (same side moves twice) | `E0382` use of moved value |
| passing `Game::new()` to a function expecting `Game<BlackToMove>` | `E0308` mismatched types |
| reading `game.position` directly | `E0616` private field |
| `impl Side for MyOwnSide` | `E0277` trait `Sealed` not implemented |

> Stable `rustdoc` checks that each snippet fails to compile, but not the exact error code (only nightly
> checks codes). Each snippet was also compiled on its own to confirm it fails with exactly the code listed.

## Techniques used

| Technique | Where |
|---|---|
| **Phantom type parameters** | [`Game<S>` with `PhantomData<S>`](chess-core/src/game.rs#L86), [sealed `Side` trait](chess-core/src/game.rs#L40), [`play` consumes `self`](chess-core/src/game.rs#L215), [`compile_fail` proof](chess-core/src/game.rs#L195), [`AnyGame` boundary](chess-core/src/game/any_game.rs#L19) |
| **TryFrom / TryInto** | [`Square: TryFrom<&str>`](chess-core/src/square.rs#L81) (`"e4"`), [`Square: TryFrom<u8>`](chess-core/src/square.rs#L106), [`Move: TryFrom<&str>`](chess-core/src/mv.rs#L52) (`"e7e8q"`), [`PieceKind: TryFrom<char>`](chess-core/src/piece.rs#L67), [`Piece: TryFrom<char>`](chess-core/src/piece.rs#L143), [`Position: TryFrom<&str>`](chess-core/src/fen.rs#L28) (FEN), [`text.try_into()?` in the TUI](chess-tui/src/prompt.rs#L69) |
| **Error handling** | Hand-written [`ParseError`](chess-core/src/error.rs#L10), [`FenError`](chess-core/src/error.rs#L35), [`MoveError`](chess-core/src/error.rs#L84) with `Display` + `std::error::Error`; [`From<ParseError> for FenError`](chess-core/src/error.rs#L72) so [`Piece::try_from(c)?`](chess-core/src/fen.rs#L140) works inside FEN parsing; the TUI's [`AppError`](chess-tui/src/error.rs#L9) wraps `io::Error` + all engine errors via [`From`](chess-tui/src/error.rs#L55); [`run_command`](chess-tui/src/prompt.rs#L63) uses `?` throughout; the GUI's [`SaveError`](chess-gui/src/save.rs#L14) does the same with [`From<io::Error>`](chess-gui/src/save.rs#L37) |
| **Closures / higher-order functions** | Legal moves = [pseudo-legal moves filtered by a closure](chess-core/src/movegen.rs#L107); [iterator pipeline for knight/king moves](chess-core/src/movegen.rs#L179); [promotion-expanding closure](chess-core/src/movegen.rs#L213); key bindings are a [table of boxed closures](chess-tui/src/input.rs#L12) built by the HOF [`move_cursor` that returns a closure](chess-tui/src/input.rs#L42); the help screen is [generated from that table](chess-tui/src/ui.rs#L283); the app's [`update` takes a closure](chess-tui/src/app.rs#L133) to move the game in and out of `Option`; the AI's [`search_with`](chess-core/src/ai.rs#L67) takes a progress callback; [MVV-LVA ordering](chess-core/src/ai.rs#L253) sorts by a closure key; the GUI wraps controller methods into Slint callbacks with the HOFs [`action`](chess-gui/src/bridge.rs#L164) and [`with_name`](chess-gui/src/bridge.rs#L174) |
| **`macro_rules!`** (Assignment 2) | [`sq!(e4)`](chess-core/src/macros.rs#L24): a `Square` literal checked at compile time ([`sq!(z9)` fails to build](chess-core/src/macros.rs#L20)), built on the [`const fn` parser](chess-core/src/square.rs#L93) and [used in the TUI](chess-tui/src/app.rs#L53); [`perft_tests!`](chess-core/src/macros.rs#L49) generates [one `#[test]` per perft line](chess-core/tests/perft.rs#L15) (with `#[ignore]` passed through); [`pst!`](chess-core/src/macros.rs#L92) writes 8×8 piece-square tables rank 8 on top, converted by a [`const fn`](chess-core/src/macros.rs#L101) and [used for the AI's evaluation](chess-core/src/ai/eval.rs#L27) |
| **`Arc` / shared-state concurrency** (Assignment 2) | The AI worker shares [`Arc<Mutex<SearchInfo>>`](chess-gui/src/ai_worker.rs#L43) (live progress) and an [`Arc<AtomicBool>` stop flag](chess-gui/src/ai_worker.rs#L44) with the GUI thread; the progress is [cloned into the thread](chess-gui/src/ai_worker.rs#L59) and each request gets [its own flag](chess-gui/src/ai_worker.rs#L95); the search [polls the flag](chess-core/src/ai.rs#L121); the GUI reads progress with a [non-blocking `try_lock`](chess-gui/src/ai_worker.rs#L118); the worker [joins on drop](chess-gui/src/ai_worker.rs#L127). A [core test](chess-core/src/ai.rs#L324) stops a search from another thread through an `Arc` |
| **`while let`** (Assignment 2) | The worker's message loop [`while let Ok(req) = request_rx.recv()`](chess-gui/src/ai_worker.rs#L63) runs until the GUI drops its sender; the GUI drains replies with [`while let Some(reply) = self.worker.try_reply()`](chess-gui/src/bridge.rs#L54); the TUI's [undo everything](chess-tui/src/app.rs#L297) |

Not required, but used: `Rc<RefCell<…>>` for the GUI's single-threaded shared state, `mpsc` channels,
`HashMap` for repetition counts, `std::hash` for position keys, `#[must_use]`, `#[expect(lint, reason)]`,
let-chains (edition 2024), and `#![forbid(unsafe_code)]` in the engine.

## Architecture

```
phantom-chess/                Cargo workspace
├── chess-core/               the rules engine (library, no dependencies, no unsafe)
│   ├── src/
│   │   ├── color.rs piece.rs square.rs mv.rs   primitive types + TryFrom parsing
│   │   ├── error.rs                            ParseError, FenError, MoveError
│   │   ├── board.rs position.rs                64-square mailbox board; full game state
│   │   ├── fen.rs                              FEN parsing (strict validation) and printing
│   │   ├── movegen.rs                          attacks, move generation, legality, perft
│   │   ├── outcome.rs                          results; mate/stalemate/draw rules
│   │   ├── macros.rs                           sq!, perft_tests!, pst!
│   │   ├── ai.rs  ai/eval.rs                   alpha-beta search; material + piece-square evaluation
│   │   ├── game.rs  game/any_game.rs           phantom-type layer + runtime wrapper
│   └── tests/                                  fen, perft, rules, typestate
├── chess-tui/                terminal front-end (Ratatui)
│   └── src/  main.rs app.rs prompt.rs input.rs ui.rs save.rs error.rs
└── chess-gui/                graphical front-end (Slint, Assignment 2)
    ├── ui/board.slint        the window: board cells, side panel, promotion chooser
    └── src/  main.rs
              controller.rs   GUI game state, no Slint (unit-tested)
              bridge.rs       Slint models + callbacks; talks to the AI worker
              ai_worker.rs    AI thread: channels, Arc<AtomicBool>, Arc<Mutex<SearchInfo>>
              save.rs         saves/<name>.fen + SaveError
```

There are three layers:
1. **`Position`**: the untyped engine (board, side to move, castling rights, en passant, clocks).
   Its public `make_move` checks the move and returns `Result<(), MoveError>`, so a `Position` can never be
   put into an illegal state from outside. The fast unchecked version is crate-private.
2. **`Game<S>`**: a thin typestate wrapper over `Position` that adds history and repetition counting.
   It contains no rules logic of its own.
3. **`AnyGame`**: the runtime enum the UI stores.

Legality uses a simple, verifiable strategy: generate pseudo-legal moves, play each on a copy, and
discard those that leave the mover's king attacked. Castling additionally checks that the king's start,
transit and destination squares are safe.

## Rules implemented

Everything in standard chess:
- all piece moves and captures
- castling: both sides, never out of, through or into check; rights are lost on king or rook moves and on rook captures
- en passant, including the rare case where it would expose the king along the rank
- promotion to queen, rook, bishop or knight
- check, checkmate and stalemate
- draws by the 50-move rule, threefold repetition and insufficient material
  (K v K, K+B v K, K+N v K, and K+B v K+B with same-coloured bishops); repetition only counts an
  en-passant square when an en-passant capture is actually possible
- resignation and draw by agreement as UI actions

FEN loading is strict and rejects impossible positions with a precise error:
- a missing or extra king
- a pawn on the first or last rank
- castling rights without the king and rook on their start squares
- an en-passant square with no pawn that just moved two squares
- the side *not* to move being in check

## Testing

```bash
cargo test --workspace                                # all fast tests (unit, integration, doc)
cargo test -p chess-core --release -- --ignored       # slow depth-4 perft tests
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

- **Perft** counts every legal move sequence to a fixed depth and compares the totals with
  published values. All of these match:

  | Position | Depth 1 | Depth 2 | Depth 3 | Depth 4 |
  |---|---|---|---|---|
  | Start position | 20 | 400 | 8,902 | 197,281 |
  | "Kiwipete" | 48 | 2,039 | 97,862 | 4,085,603 |
  | Position 3 | 14 | 191 | 2,812 | 43,238 |
  | Position 4 | 6 | 264 | 9,467 | 422,333 |
  | Position 5 | 44 | 1,486 | 62,379 | 2,103,487 |
  | Position 6 | 46 | 2,079 | 89,890 | not tested |

- **Rule scenarios** ([`tests/rules.rs`](chess-core/tests/rules.rs)) cover castling through, into and out of
  check, en passant, all four promotions, fool's mate, stalemate, and every `MoveError` reason.
- **Typestate** ([`tests/typestate.rs`](chess-core/tests/typestate.rs)) plays fool's mate through
  `Game<WhiteToMove>` → `Game<BlackToMove>` → … → `BlackWins(Checkmate)`, and tests each draw rule.
- **FEN** ([`tests/fen.rs`](chess-core/tests/fen.rs)) round-trips valid positions and checks that every kind of
  malformed FEN produces the right error variant.
- **TUI** unit tests drive the app through its key table and render frames with Ratatui's `TestBackend`
  at several terminal sizes.
- **AI** ([`ai.rs`](chess-core/src/ai.rs), [`ai/eval.rs`](chess-core/src/ai/eval.rs)): finds mate in one for both
  colours, takes a free queen, doesn't hang its queen, has no move when checkmated, returns a legal move
  within 500 ms of being stopped from another thread (and even when stopped before it starts), reports
  depths 1, 2, 3 to its callback, orders captures by MVV-LVA; the evaluation is symmetric between colours.
- **AI worker** ([`ai_worker.rs`](chess-gui/src/ai_worker.rs)): replies carry the right request id, `try_reply`
  doesn't block, `stop` ends a deep search, a new request supersedes the old one, progress is published,
  the notify callback fires, and dropping the worker mid-search joins promptly.
- **GUI controller** ([`controller_tests.rs`](chess-gui/src/controller_tests.rs)): click-to-move, illegal
  clicks, promotion and cancel, fool's mate with the king highlighted, undo (two plies against the computer),
  flipping, move-list numbering, save/load, and ignoring a stale computer move.
- **Macros**: `sq!` matches runtime parsing on all 64 squares; `pst!` puts rank 8 at the top.

## Roadmap

- **Assignment 1**: the engine plus the terminal UI.
- **Assignment 2** (this release):
  - ✅ `macro_rules!` macros: `sq!(e4)` square literals, generated perft tests, piece-square tables
  - ✅ an alpha-beta AI opponent on a worker thread (`Arc<AtomicBool>` stop flag, `Arc<Mutex<…>>` progress, `while let` message loop)
  - ✅ a Slint GUI
- Possible extras: a game-over overlay in the GUI, playing the computer in the TUI, SVG piece graphics.
