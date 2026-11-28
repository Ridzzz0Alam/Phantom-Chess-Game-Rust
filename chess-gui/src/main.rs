//! Graphical chess front-end. The Slint board arrives in Phase 9; until then
//! this binary demonstrates the background AI worker on the start position.

mod ai_worker;

use ai_worker::AiWorker;
use chess_core::Position;
use std::time::Duration;

fn main() {
    println!("phantom-chess GUI: board not implemented yet (Phase 9).");
    println!("AI worker demo: thinking about the start position for up to 2 s...");

    let mut worker = AiWorker::spawn();
    let id = worker.start(Position::startpos(), 6);
    let mut waited = Duration::ZERO;
    let step = Duration::from_millis(50);
    // The real GUI polls once per frame instead of sleeping in a loop.
    let reply = loop {
        if let Some(reply) = worker.try_reply().filter(|r| r.id == id) {
            break reply;
        }
        if waited >= Duration::from_secs(2) {
            worker.stop();
        }
        std::thread::sleep(step);
        waited += step;
    };
    let last = worker.progress();
    match reply.info.best_move {
        Some(mv) => println!(
            "best move {mv} (depth {}, score {} cp, {} nodes)",
            last.depth, reply.info.score, reply.info.nodes
        ),
        None => println!("no legal moves"),
    }
}
