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

//! Contract tests — one per RenderSession invariant, on a scripted fake
//! backend (no photos, no real renders). Invariant numbers are those listed in
//! the `render_session` module docs; inv. 1 (one session per photo) and
//! inv. 7 (single facade, zero sparse invokes) are app/UI-side and gated
//! there (open command = close+create; grep gate on the migrated files).

use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc as std_mpsc};
use std::time::Duration;

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use super::{
    BackendTimings, CancelToken, EmitResult, REFINE_IDLE_MS, RefineKind, RefinePlan, RenderBackend,
    RenderKind, RenderOutcome, RenderOutput, RenderSession, RenderTerminal, SessionEvent,
};

/// Scripted backend: every render signals its start (with generation), then
/// consumes one gate token per seam — the test paces each seam explicitly.
/// `honor_cancel = false` renders to completion even when stale, which is the
/// only way to exercise the actor's emit-gate (inv. 5) instead of the
/// backend's own cooperative exit (inv. 6).
struct GatedBackend {
    seams: usize,
    honor_cancel: bool,
    /// Full-res refine script: interactive states (< 1000) plan a refine to
    /// `state + 1000`. Off by default so the pre-refine contract tests are
    /// untouched.
    refine: bool,
    started: UnboundedSender<u64>,
    gate: Mutex<std_mpsc::Receiver<()>>,
    fail_generations: Mutex<HashSet<u64>>,
    renders: AtomicUsize,
    concurrent: AtomicUsize,
    max_concurrent: AtomicUsize,
    /// (generation, seam index) where a stale render cooperatively stopped.
    stopped_at: Mutex<Vec<(u64, usize)>>,
}

impl GatedBackend {
    fn new(seams: usize, honor_cancel: bool) -> (Arc<Self>, Rig) {
        Self::build(seams, honor_cancel, false)
    }

    fn build(seams: usize, honor_cancel: bool, refine: bool) -> (Arc<Self>, Rig) {
        let (started_tx, started_rx) = unbounded_channel();
        let (gate_tx, gate_rx) = std_mpsc::channel();
        let backend = Arc::new(Self {
            seams,
            honor_cancel,
            refine,
            started: started_tx,
            gate: Mutex::new(gate_rx),
            fail_generations: Mutex::new(HashSet::new()),
            renders: AtomicUsize::new(0),
            concurrent: AtomicUsize::new(0),
            max_concurrent: AtomicUsize::new(0),
            stopped_at: Mutex::new(Vec::new()),
        });
        (
            backend,
            Rig {
                started: started_rx,
                gate: gate_tx,
            },
        )
    }
}

/// Test-side controls: observe render starts, release seams one by one.
struct Rig {
    started: UnboundedReceiver<u64>,
    gate: std_mpsc::Sender<()>,
}

impl Rig {
    async fn render_started(&mut self) -> u64 {
        recv_timeout(&mut self.started).await
    }

    fn release_seam(&self) {
        self.gate.send(()).expect("gate receiver gone");
    }
}

/// Decrements the concurrency counter on every exit path.
struct ConcurrencyGuard<'a>(&'a AtomicUsize);

impl Drop for ConcurrencyGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl RenderBackend for GatedBackend {
    type State = u32;
    type Frame = u32;

    fn render(
        &self,
        state: &u32,
        cancel: &CancelToken,
        _timings: &mut BackendTimings,
    ) -> Result<RenderOutput<u32>, String> {
        self.renders.fetch_add(1, Ordering::SeqCst);
        let now = self.concurrent.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_concurrent.fetch_max(now, Ordering::SeqCst);
        let _guard = ConcurrencyGuard(&self.concurrent);

        self.started
            .send(cancel.generation())
            .map_err(|_| "test rig gone".to_string())?;
        if self
            .fail_generations
            .lock()
            .unwrap()
            .remove(&cancel.generation())
        {
            return Err(format!("scripted failure gen {}", cancel.generation()));
        }
        for seam in 0..self.seams {
            // The gate is the "operator work" before this seam; the seam
            // itself is the staleness check, exactly like the pipeline's
            // cache cuts.
            self.gate
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(5))
                .map_err(|_| "gate timeout".to_string())?;
            if self.honor_cancel && cancel.is_stale() {
                self.stopped_at
                    .lock()
                    .unwrap()
                    .push((cancel.generation(), seam));
                return Ok(RenderOutput::Superseded);
            }
        }
        Ok(RenderOutput::Frame(*state))
    }

    fn refine_plan(&self, state: &u32, _completed: RenderKind) -> Option<RefinePlan<u32>> {
        (self.refine && *state < 1000).then_some(RefinePlan {
            kind: RefineKind::FullResolution,
            delay_ms: REFINE_IDLE_MS,
            state: *state + 1000,
        })
    }
}

fn event_name(event: &SessionEvent<u32>) -> &'static str {
    match event {
        SessionEvent::Frame { .. } => "frame",
        SessionEvent::Error { .. } => "error",
        SessionEvent::RefineStarted { .. } => "refine-start",
    }
}

fn open_session(
    backend: Arc<GatedBackend>,
) -> (
    RenderSession<GatedBackend>,
    UnboundedReceiver<SessionEvent<u32>>,
    UnboundedReceiver<RenderTerminal>,
) {
    let (event_tx, event_rx) = unbounded_channel();
    let (terminal_tx, terminal_rx) = unbounded_channel();
    let session = RenderSession::open(
        backend,
        move |event| {
            let _ = event_tx.send(event);
            EmitResult::default()
        },
        move |terminal| {
            let _ = terminal_tx.send(terminal);
        },
    );
    (session, event_rx, terminal_rx)
}

async fn recv_timeout<T>(rx: &mut UnboundedReceiver<T>) -> T {
    tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .expect("timed out waiting on channel")
        .expect("channel closed")
}

async fn next_frame(rx: &mut UnboundedReceiver<SessionEvent<u32>>) -> (u64, u32) {
    match recv_timeout(rx).await {
        SessionEvent::Frame {
            generation, frame, ..
        } => (generation, frame),
        SessionEvent::Error {
            generation,
            message,
        } => {
            panic!("expected frame, got error gen {generation}: {message}")
        }
        SessionEvent::RefineStarted { generation } => {
            panic!("expected frame, got refine-start gen {generation}")
        }
    }
}

async fn next_terminal(rx: &mut UnboundedReceiver<RenderTerminal>) -> RenderTerminal {
    recv_timeout(rx).await
}

/// A refine of the edit on screen keeps that edit's id under a new generation
/// and renders as a full pass with no interactive frame first — the viewport
/// asking another region of the same edit. It is refused while the newest edit
/// has not emitted, so the latest-wins slot never trades a pending edit for it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn refine_current_keeps_the_edit_and_never_displaces_a_pending_one() {
    let (backend, mut rig) = GatedBackend::new(1, true);
    let (session, mut events, mut terminals) = open_session(backend.clone());
    let frame = |event: SessionEvent<u32>| match event {
        SessionEvent::Frame {
            generation,
            edit_id,
            frame,
        } => (generation, edit_id, frame),
        other => panic!("expected frame, got {}", event_name(&other)),
    };

    session.set(7);
    assert_eq!(rig.render_started().await, 1);
    assert!(
        !session.refine_current(|state| Some(*state + 500)),
        "the edit in flight has not emitted: no refine of it yet"
    );
    rig.release_seam();
    assert_eq!(frame(recv_timeout(&mut events).await), (1, 1, 7));
    assert_eq!(
        next_terminal(&mut terminals).await.kind,
        RenderKind::Interactive
    );

    assert!(session.refine_current(|state| {
        assert_eq!(*state, 7, "the refine derives from the snapshot on screen");
        Some(*state + 500)
    }));
    assert_eq!(rig.render_started().await, 2, "a new generation");
    rig.release_seam();
    assert_eq!(
        frame(recv_timeout(&mut events).await),
        (2, 1, 507),
        "same edit id: the refine composes with that edit's base"
    );
    let terminal = next_terminal(&mut terminals).await;
    assert_eq!(terminal.kind, RenderKind::Full);
    assert_eq!(terminal.edit_id, 1);

    assert!(!session.refine_current(|_| None), "nothing to refine");

    session.set(9);
    assert_eq!(rig.render_started().await, 3);
    assert!(
        !session.refine_current(|state| Some(*state + 500)),
        "a newer edit is owed its own frame first"
    );
    rig.release_seam();
    assert_eq!(frame(recv_timeout(&mut events).await), (3, 2, 9));
    session.close().await;
    assert_eq!(backend.renders.load(Ordering::SeqCst), 3);
}

/// Inv. 5 — a frame older than the newest input is dropped at the actor's
/// emit-gate. The backend here IGNORES staleness and completes the obsolete
/// render: its finished frame must still never leave the actor.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stale_frame_is_never_emitted() {
    let (backend, mut rig) = GatedBackend::new(1, false);
    let (session, mut events, mut terminals) = open_session(backend);

    session.set(1);
    assert_eq!(rig.render_started().await, 1);
    session.set(2); // gen 1 is now stale, but the backend will finish it
    rig.release_seam(); // gen 1 COMPLETES with a frame → emit-gate must drop it
    assert_eq!(rig.render_started().await, 2);
    rig.release_seam();

    let (generation, frame) = next_frame(&mut events).await;
    assert_eq!(
        (generation, frame),
        (2, 2),
        "the stale gen-1 frame leaked through the emit-gate"
    );
    let dropped = next_terminal(&mut terminals).await;
    assert_eq!(
        (dropped.generation, dropped.outcome),
        (1, RenderOutcome::DroppedAtEmitGate)
    );
    assert_eq!(
        next_terminal(&mut terminals).await.outcome,
        RenderOutcome::Emitted
    );
    session.close().await;
}

/// Inv. 9 (+6) — close() cancels the in-flight render at its next seam and
/// WAITS for the loop to wind down; nothing is emitted afterwards.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn close_cancels_inflight_and_awaits_shutdown() {
    let (backend, mut rig) = GatedBackend::new(4, true);
    let (session, mut events, _terminals) = open_session(backend.clone());

    session.set(1);
    assert_eq!(rig.render_started().await, 1);
    // Synchronous half of close(): the generation bump + sender drop happen
    // BEFORE the seam is released, so the render deterministically sees the
    // cancellation at seam 0.
    let wind_down = session.begin_close().expect("loop task present");
    rig.release_seam(); // seam 0: sees the close bump → cooperative exit

    tokio::time::timeout(Duration::from_secs(5), wind_down)
        .await
        .expect("close must return once the render reaches its next seam")
        .expect("loop task panicked");
    assert_eq!(backend.stopped_at.lock().unwrap().as_slice(), &[(1, 0)]);
    assert!(
        events.try_recv().is_err(),
        "no frame may be emitted after close"
    );
}
