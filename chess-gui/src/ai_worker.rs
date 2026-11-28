//! Background thread that runs the chess AI so the GUI never blocks.
//!
//! - Requests go to the worker over one channel and results come back over a
//!   second one; the GUI polls with [`AiWorker::try_reply`] (never blocking).
//! - Each request carries its own `Arc<AtomicBool>` stop flag. Starting a new
//!   search or calling [`AiWorker::stop`] sets the current flag, so a stale
//!   search ends within a few thousand nodes.
//! - Live progress (depth, best move, nodes) is shared through
//!   `Arc<Mutex<SearchInfo>>`. The worker locks it only for the instant it
//!   copies in a finished iteration, never during the search itself.

use chess_core::Position;
use chess_core::ai::{self, SearchInfo};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError, TryLockError};
use std::thread::{self, JoinHandle};

/// Identifies one search request, so late replies to old requests can be ignored.
pub type RequestId = u64;

/// A finished search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchReply {
    /// The request this answers (see [`AiWorker::start`]).
    pub id: RequestId,
    /// Result of the last completed depth.
    pub info: SearchInfo,
}

/// One job for the worker thread.
struct SearchRequest {
    id: RequestId,
    position: Position,
    max_depth: u8,
    stop: Arc<AtomicBool>,
}

/// Handle to the AI thread. Dropping it stops the search and joins the thread.
pub struct AiWorker {
    requests: Option<Sender<SearchRequest>>,
    replies: Receiver<SearchReply>,
    progress: Arc<Mutex<SearchInfo>>,
    current_stop: Arc<AtomicBool>,
    next_id: RequestId,
    handle: Option<JoinHandle<()>>,
}

impl AiWorker {
    /// Starts the worker thread. `notify` runs on the worker thread right after
    /// each reply is sent; the GUI uses it to wake its event loop.
    pub fn spawn_with_notify<F>(notify: F) -> AiWorker
    where
        F: Fn() + Send + 'static,
    {
        let (request_tx, request_rx) = mpsc::channel::<SearchRequest>();
        let (reply_tx, reply_rx) = mpsc::channel();
        let progress = Arc::new(Mutex::new(SearchInfo::default()));
        let shared = Arc::clone(&progress);

        let handle = thread::spawn(move || {
            // Ends when the GUI drops its `Sender` (or the reply side is gone).
            while let Ok(req) = request_rx.recv() {
                publish(&shared, SearchInfo::default());
                let info = ai::search_with(&req.position, req.max_depth, &req.stop, |info| {
                    publish(&shared, *info);
                });
                if reply_tx.send(SearchReply { id: req.id, info }).is_err() {
                    break;
                }
                notify();
            }
        });

        AiWorker {
            requests: Some(request_tx),
            replies: reply_rx,
            progress,
            current_stop: Arc::new(AtomicBool::new(false)),
            next_id: 0,
            handle: Some(handle),
        }
    }

    /// Cancels any running search and queues a new one. Returns the id its
    /// reply will carry; replies with any other id are stale.
    pub fn start(&mut self, position: Position, max_depth: u8) -> RequestId {
        self.stop();
        self.current_stop = Arc::new(AtomicBool::new(false));
        self.next_id += 1;
        let request = SearchRequest {
            id: self.next_id,
            position,
            max_depth,
            stop: Arc::clone(&self.current_stop),
        };
        if let Some(tx) = &self.requests {
            // Fails only if the worker thread has died; `try_reply` then
            // simply never yields this id.
            let _ = tx.send(request);
        }
        self.next_id
    }

    /// Asks the running search (if any) to finish now with its best move so far.
    pub fn stop(&self) {
        self.current_stop.store(true, Ordering::Relaxed);
    }

    /// A finished search, if one is waiting. Never blocks.
    pub fn try_reply(&self) -> Option<SearchReply> {
        self.replies.try_recv().ok()
    }

    /// Snapshot of the current search's progress, or `None` if the worker is
    /// writing it at this very instant. Uses `try_lock`, so the GUI thread
    /// never waits on the worker; callers simply try again on their next tick.
    pub fn progress(&self) -> Option<SearchInfo> {
        match self.progress.try_lock() {
            Ok(info) => Some(*info),
            Err(TryLockError::Poisoned(poisoned)) => Some(*poisoned.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }
}

impl Drop for AiWorker {
    fn drop(&mut self) {
        self.stop();
        // Closing the request channel ends the worker's `while let` loop.
        self.requests = None;
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Copies `info` into the shared progress slot, holding the lock only for the copy.
fn publish(progress: &Mutex<SearchInfo>, info: SearchInfo) {
    *progress.lock().unwrap_or_else(PoisonError::into_inner) = info;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// A worker without a wake-up callback (tests poll with `try_reply`).
    fn spawn() -> AiWorker {
        AiWorker::spawn_with_notify(|| {})
    }

    /// Polls until a reply arrives (tests only; the GUI never waits like this).
    fn wait_reply(worker: &AiWorker) -> SearchReply {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(reply) = worker.try_reply() {
                return reply;
            }
            assert!(Instant::now() < deadline, "no reply from AI worker");
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn mate_in_one() -> Position {
        Position::try_from("6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1").unwrap()
    }

    #[test]
    fn worker_finds_mate_in_one() {
        let mut worker = spawn();
        let id = worker.start(mate_in_one(), 3);
        let reply = wait_reply(&worker);
        assert_eq!(reply.id, id);
        assert_eq!(reply.info.best_move.unwrap().to_string(), "a1a8");
    }

    #[test]
    fn try_reply_does_not_block_while_searching() {
        let mut worker = spawn();
        worker.start(Position::startpos(), ai::MAX_DEPTH);
        let asked = Instant::now();
        assert_eq!(worker.try_reply(), None);
        assert!(asked.elapsed() < Duration::from_millis(50));
    }

    #[test]
    fn stop_ends_a_deep_search_with_a_legal_move() {
        let mut worker = spawn();
        let id = worker.start(Position::startpos(), ai::MAX_DEPTH);
        thread::sleep(Duration::from_millis(100));
        worker.stop();
        let reply = wait_reply(&worker);
        assert_eq!(reply.id, id);
        let mv = reply.info.best_move.unwrap();
        assert!(Position::startpos().legal_moves().contains(&mv));
    }

    #[test]
    fn new_request_supersedes_the_old_one() {
        let mut worker = spawn();
        let old = worker.start(Position::startpos(), ai::MAX_DEPTH);
        let new = worker.start(mate_in_one(), 3);
        assert_ne!(old, new);
        assert_eq!(wait_reply(&worker).id, old);
        let latest = wait_reply(&worker);
        assert_eq!(latest.id, new);
        assert_eq!(latest.info.best_move.unwrap().to_string(), "a1a8");
    }

    #[test]
    fn progress_is_published_during_search() {
        let mut worker = spawn();
        worker.start(Position::startpos(), ai::MAX_DEPTH);
        let deadline = Instant::now() + Duration::from_secs(10);
        let published = |w: &AiWorker| {
            w.progress()
                .is_some_and(|p| p.depth > 0 && p.best_move.is_some())
        };
        while !published(&worker) {
            assert!(Instant::now() < deadline, "no progress published");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn notify_runs_after_each_reply() {
        let (tx, rx) = mpsc::channel();
        let mut worker = AiWorker::spawn_with_notify(move || {
            let _ = tx.send(());
        });
        worker.start(mate_in_one(), 2);
        assert!(rx.recv_timeout(Duration::from_secs(10)).is_ok());
        assert!(worker.try_reply().is_some());
    }

    #[test]
    fn dropping_the_worker_mid_search_joins_promptly() {
        let mut worker = spawn();
        worker.start(Position::startpos(), ai::MAX_DEPTH);
        thread::sleep(Duration::from_millis(50));
        let asked = Instant::now();
        drop(worker);
        assert!(asked.elapsed() < Duration::from_secs(1));
    }
}
