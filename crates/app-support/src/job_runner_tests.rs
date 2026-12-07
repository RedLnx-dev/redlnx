// RedLnx - 2026 - Read the manifesto : https://redlnx.dev
// Agpl3 - © Daniele Di Egidio
//
//
//                  ▄
//                  █   ▄
//                 █▀  ▄▀
//               ▄██▒▄▄█
//              ▄███▄▄███▄▄
//    ▒▒▒▒▒▒▒▒▒▄████████████      ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
//      ▒▒▒▒▒▒▀███████████▄██▄    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
//        ▒▒▒▒▄████████████████   ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
//           ▄████████████████    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
//          ▄███████████▀▀▀▀▀▀    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
//          ██████▀▒▒▀██▄         ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
//         ████▀▀▒▒▒▒▒▀██▄
//        ██▀▀       ▒▒▒███
//       ▀▀              ▀▀█
//
//    "The old world is dying, and the new world struggles to be born: now is the time of monsters."
//    A. Gramsci
//

use super::*;
use crate::governor::{GovernorSettings, JobKind, governor};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;
#[derive(Clone)]
struct Item {
    id: usize,
    fail: bool,
}
struct SyntheticSink {
    queue: Vec<Item>,
    cursor: usize,
    consumed_batches: Vec<Vec<usize>>,
    failed_marks: Vec<(usize, &'static str)>,
    finalized: bool,
    pause_after_batches: Option<(usize, &'static AtomicBool)>,
    consume_error: Option<&'static str>,
    batch_events: Option<mpsc::Sender<usize>>,
    first_batch_gate: Option<mpsc::Receiver<()>>,
    gate_after_batches: Option<(usize, mpsc::Receiver<()>)>,
    done_counter: Option<Arc<AtomicUsize>>,
    permits_at_finalize: Option<usize>,
    consume_panic: bool,
    finalize_pause: Option<&'static AtomicBool>,
}

impl SyntheticSink {
    fn new(items: Vec<Item>) -> Self {
        SyntheticSink {
            queue: items,
            cursor: 0,
            consumed_batches: Vec::new(),
            failed_marks: Vec::new(),
            finalized: false,
            pause_after_batches: None,
            consume_error: None,
            batch_events: None,
            first_batch_gate: None,
            gate_after_batches: None,
            done_counter: None,
            permits_at_finalize: None,
            consume_panic: false,
            finalize_pause: None,
        }
    }

    fn done_ids(&self) -> Vec<usize> {
        self.consumed_batches.iter().flatten().copied().collect()
    }
}
#[derive(Debug, PartialEq)]
struct Event {
    phase: String,
    done: usize,
    failed: usize,
}

impl JobSink for SyntheticSink {
    type Work = Item;
    type Prepared = usize; // "decoded" payload = the id
    type Progress = Event;

    fn kind(&self) -> &'static str {
        "synthetic"
    }

    fn next_batch(&mut self, limit: i64) -> Result<Vec<Item>, String> {
        // Terminal-state NOT EXISTS semantics: hand out each item once;
        // skipped (unmarked) items would be re-claimable on a new run,
        // which the resume test exercises by resetting the cursor.
        let end = (self.cursor + limit as usize).min(self.queue.len());
        let batch = self.queue[self.cursor..end].to_vec();
        self.cursor = end;
        Ok(batch)
    }

    fn mark_failed(&mut self, work: &Item, reason: &'static str) -> Result<(), String> {
        self.failed_marks.push((work.id, reason));
        Ok(())
    }

    fn consume(&mut self, batch: Vec<(Item, usize)>) -> Result<(), String> {
        if let Some(error) = self.consume_error {
            return Err(error.to_string());
        }
        if self.consume_panic {
            panic!("synthetic sink panic");
        }
        self.consumed_batches
            .push(batch.iter().map(|(work, _)| work.id).collect());
        if let Some(counter) = &self.done_counter {
            counter.store(self.done_ids().len(), Ordering::SeqCst);
        }
        if let Some(events) = &self.batch_events {
            let _ = events.send(self.done_ids().len());
        }
        if let Some((after, pause)) = self.pause_after_batches
            && self.consumed_batches.len() >= after
        {
            pause.store(true, Ordering::SeqCst);
        }
        if self.consumed_batches.len() == 1
            && let Some(gate) = self.first_batch_gate.take()
        {
            let _ = gate.recv_timeout(Duration::from_secs(30));
        }
        if let Some((after, _)) = self.gate_after_batches.as_ref()
            && self.consumed_batches.len() == *after
            && let Some((_, gate)) = self.gate_after_batches.take()
        {
            let _ = gate.recv_timeout(Duration::from_secs(30));
        }
        Ok(())
    }

    fn snapshot(
        &mut self,
        phase: &str,
        done_run: usize,
        failed_run: usize,
        _elapsed: Duration,
    ) -> Event {
        Event {
            phase: phase.to_string(),
            done: done_run,
            failed: failed_run,
        }
    }

    fn pending_after_run(&mut self) -> Result<i64, String> {
        let terminal = self.done_ids().len() + self.failed_marks.len();
        Ok(self.queue.len() as i64 - terminal as i64)
    }

    fn finalize(
        &mut self,
        emit: &mut dyn FnMut(&mut Self, &str) -> Result<(), String>,
        _pause: &AtomicBool,
    ) -> Result<bool, String> {
        emit(self, "finalize")?;
        self.finalized = true;
        self.permits_at_finalize = Some(crate::governor::governor().gpu_permits_available());
        if let Some(pause) = self.finalize_pause {
            pause.store(true, Ordering::SeqCst);
        }
        Ok(true)
    }
}

fn quota() -> crate::governor::Quota {
    governor().force_quiet();
    governor().configure(GovernorSettings {
        workers: 2,
        gpu_batch: 4,
    });
    governor()
        .acquire_blocking(JobKind::Embedding)
        .expect("test quota")
}

fn items(n: usize) -> Vec<Item> {
    (0..n).map(|id| Item { id, fail: false }).collect()
}

fn run(
    sink: &mut SyntheticSink,
    consume_batch: usize,
    max_items: Option<usize>,
    pause: &AtomicBool,
) -> (RunSummary, Vec<Event>) {
    // Serialize against the governor tests (shared process Governor).
    let _serial = crate::governor::test_lock();
    let events = Mutex::new(Vec::new());
    let mut q = quota();
    let summary = run_batch_job(
        sink,
        |work: &Item| {
            if work.fail {
                PrepareOutcome::Failed("decode")
            } else {
                PrepareOutcome::Ready(work.id)
            }
        },
        &mut q,
        &RunnerOptions {
            db_batch: 1000,
            consume_batch,
            max_items,
            prepared_bytes_budget: 0,
        },
        pause,
        |event| events.lock().unwrap().push(event),
    )
    .expect("run");
    (summary, events.into_inner().unwrap())
}

#[test]
fn golden_full_run_batches_marks_and_final_event() {
    let mut sink = SyntheticSink::new(items(10));
    let pause = AtomicBool::new(false);
    let (summary, events) = run(&mut sink, 4, None, &pause);

    // Outcomes: every item terminal-done, none failed, queue exhausted.
    assert_eq!(summary.done, 10);
    assert_eq!(summary.failed, 0);
    assert!(!summary.paused);
    let mut done = sink.done_ids();
    done.sort_unstable();
    assert_eq!(done, (0..10).collect::<Vec<_>>());

    // Flush rule: full consume-batches of 4, remainder 2 at drain
    // (`>= gpu_batch || (!channel_open && !empty)`).
    let sizes: Vec<usize> = sink.consumed_batches.iter().map(Vec::len).collect();
    assert_eq!(sizes, vec![4, 4, 2]);

    // Events: first consumed batch emits immediately (throttle seeded
    // 1s in the past), the run ends with exactly one "done" snapshot
    // carrying the final counters; finalize ran at queue exhaustion
    // and emitted its own phase before the final event.
    assert_eq!(events.first().map(|e| e.phase.as_str()), Some("running"));
    assert!(sink.finalized);
    let final_event = events.last().expect("final event");
    assert_eq!(
        (
            final_event.phase.as_str(),
            final_event.done,
            final_event.failed
        ),
        ("done", 10, 0)
    );
    assert!(events.iter().any(|e| e.phase == "finalize"));
}

#[test]
fn consumer_failure_closes_full_channel_and_propagates() {
    let _serial = crate::governor::test_lock();
    let mut sink = SyntheticSink::new(items(64));
    sink.consume_error = Some("injected consume failure");
    let pause = AtomicBool::new(false);
    let mut q = quota();

    let error = run_batch_job(
        &mut sink,
        |work: &Item| PrepareOutcome::Ready(work.id),
        &mut q,
        &RunnerOptions {
            db_batch: 1000,
            consume_batch: 1,
            max_items: None,
            prepared_bytes_budget: 0,
        },
        &pause,
        |_| {},
    )
    .err()
    .expect("consumer failure propagates");

    assert_eq!(error, "injected consume failure");
    assert!(!sink.finalized);
}

#[test]
fn golden_mid_run_pause_skips_unprepared_items_and_resumes() {
    static PAUSE: AtomicBool = AtomicBool::new(false);
    PAUSE.store(false, Ordering::SeqCst);
    let mut sink = SyntheticSink::new(items(64));
    // Flip the pause after the first consumed batch: in-flight prepares
    // may still land, later items are Skipped (left unmarked).
    sink.pause_after_batches = Some((1, &PAUSE));
    let (summary, events) = run(&mut sink, 4, None, &PAUSE);

    assert!(summary.paused);
    assert!(summary.done >= 4, "the in-flight batch completed");
    let terminal = summary.done + summary.failed;
    assert!(
        terminal < 64,
        "pause left items unmarked (got {terminal}/64 terminal)"
    );
    assert!(!sink.finalized, "finalize never runs on pause");
    assert_eq!(events.last().map(|e| e.phase.as_str()), Some("paused"));

    // Resume = a new run claims exactly the non-terminal remainder
    // (state lives in the queue, nothing was lost).
    let done_before = summary.done;
    let mut marked: Vec<usize> = sink.done_ids();
    marked.extend(sink.failed_marks.iter().map(|(id, _)| *id));
    let remainder: Vec<Item> = (0..64)
        .filter(|id| !marked.contains(id))
        .map(|id| Item { id, fail: false })
        .collect();
    let mut resumed = SyntheticSink::new(remainder);
    PAUSE.store(false, Ordering::SeqCst);
    let (second, _) = run(&mut resumed, 4, None, &PAUSE);
    assert_eq!(done_before + second.done, 64);
    assert!(resumed.finalized, "finalize runs when the queue drains");
}
