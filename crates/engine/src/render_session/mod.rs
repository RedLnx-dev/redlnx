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

//! RenderSession: the actor that is the only UI-to-backend door for the
//! interactive develop render. It upholds 9 numbered invariants;
//! pacing and coalescing live here, not in the client.
//!
//! - **Mailbox = 1-slot latest-wins** (`tokio::sync::watch` over the complete
//!   immutable edit-state snapshot). Intermediate inputs are dropped by design
//!   (inv. 3); there is never a queue.
//! - **One monotonic generation counter, owner = this actor** (inv. 2). Every
//!   pixel-changing `set` bumps it; every frame carries its render generation.
//! - **Max 1 render in flight** (inv. 4): the loop is sequential — it awaits
//!   the running render before reading the mailbox again.
//! - **Emit-gate** (inv. 5): a finished frame is emitted only while its
//!   generation is still the newest; a stale frame is dropped here, never
//!   client-side (the client check is a seatbelt that must never fire).
//! - **Cooperative cancellation** (inv. 6): the backend receives a
//!   [`CancelToken`] and polls `is_stale()` at its cache seams; an obsolete
//!   render stops at the NEXT seam, never mid-operator.
//! - **Errors do not kill the session** (inv. 8): a failed render emits an
//!   error event with its generation and the loop keeps serving the mailbox.
//! - **Deterministic lifecycle** (inv. 1, 9): open = create, switch = close +
//!   create, close = cancel in-flight + await the loop before returning.
//!
//! The render tier policy (which resolution a drag renders at) belongs to the
//! backend; the contract never names resolutions.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use tokio::sync::watch;
use tokio::task::JoinHandle;

#[cfg(test)]
mod tests;

/// Quiet time after the last interactive frame before the deferred refine
/// fires. Cancellation bounds only the latency of stopping a refine, not its
/// cost (measured 9.4 s at a 7728 px native tier, 4.7 s in cacorrect_rgb), so
/// the delay must exceed the slowest gesture that must not arm it: stepping
/// through a collection, measured 2.0-2.5 s per photo. A fixed delay still
/// fires on a photo the user merely stops on.
pub const REFINE_IDLE_MS: u64 = 3000;

/// The render implementation the session loop drives. The real impl is the
/// preview render path (base + checkpoint caches); tests inject fakes with
/// scripted seams/failures. `render` runs on a blocking thread (the actor
/// wraps it in `spawn_blocking`), so it may do heavy CPU work directly.
pub trait RenderBackend: Send + Sync + 'static {
    /// Complete immutable edit-state snapshot (inv. 3: whole state, never a
    /// delta).
    type State: Send + Sync + 'static;
    /// The rendered frame payload handed to the emitter.
    type Frame: Send + 'static;

    /// Identical pixels may keep their in-flight render. A release updates
    /// pacing without cancelling it; other input replaces the mailbox.
    fn submission_change(&self, _current: &Self::State, _next: &Self::State) -> SubmissionChange {
        SubmissionChange::Render
    }

    fn refine_after_release(
        &self,
        state: &Self::State,
        _rendered: &Self::State,
        completed: RenderKind,
    ) -> Option<RefinePlan<Self::State>> {
        self.refine_plan(state, completed)
    }

    /// Render one frame from `state`. Poll `cancel.is_stale()` at every cache
    /// seam and return `Superseded` when superseded (cooperative cancellation,
    /// inv. 6). `Err` is a real failure: it is reported with its generation
    /// and the session stays alive (inv. 8).
    fn render(
        &self,
        state: &Self::State,
        cancel: &CancelToken,
        timings: &mut BackendTimings,
    ) -> Result<RenderOutput<Self::Frame>, String>;

    /// Deferred full-res refine plan for a just-rendered snapshot: `Some`
    /// returns the refined (full-res) variant the actor should render after
    /// the policy delay; `None` = no refine for this snapshot (dragging,
    /// already full-res, photo fits the idle preview, …). Default: the
    /// backend has no refine pass.
    fn refine_plan(
        &self,
        _state: &Self::State,
        _completed: RenderKind,
    ) -> Option<RefinePlan<Self::State>> {
        None
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SubmissionChange {
    Render,
    Unchanged,
    Released,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RefineKind {
    ReferencePreview,
    FullResolution,
    DenoisePlane,
}

pub struct RefinePlan<S> {
    pub kind: RefineKind,
    /// Delay between the preview-tier emit and this refine. `DenoisePlane`
    /// refines are immediate finalisations (delay 0); a `FullResolution`
    /// refine carries the policy delay — 0 for an explicit zoom, the idle
    /// window for a settled edit. The backend decides; the actor only waits.
    pub delay_ms: u64,
    pub state: S,
}

/// Render-backend part of the causal interactive envelope. Every duration is
/// nested inside `backend_total_us`; lock and clone fields overlap the named
/// stages, so the fields do not sum. The formatter pins that on the wire.
#[derive(Debug, Default)]
pub struct BackendTimings {
    pub changed: String,
    pub cut: &'static str,
    pub base: &'static str,
    pub max_dim: u32,
    pub manual_lock_wait_us: u128,
    pub manual_lock_held_us: u128,
    pub base_clone_us: u128,
    pub derived_clone_us: u128,
    pub checkpoint_clone_us: u128,
    pub base_prepare_us: u128,
    pub develop_chain_us: u128,
    pub look_classify_us: u128,
    pub display_cm_us: u128,
    pub jpeg_encode_us: u128,
    pub refine_dt_ms: u64,
    pub operator_timings: Vec<(&'static str, u128)>,
}

impl BackendTimings {
    fn not_started() -> Self {
        Self {
            cut: "not-started",
            base: "not-started",
            ..Self::default()
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RenderKind {
    Provisional,
    Interactive,
    Reference,
    Full,
    DenoisePlane,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RenderOutcome {
    Emitted,
    CompletedWithoutFrame,
    SupersededBeforeBackend,
    SupersededInBackend,
    DroppedAtEmitGate,
    Error,
}

/// A completed cache warm emits nothing and ends the refine chain; it is not
/// a superseded render. Only `Frame` reaches the actor's emit gate.
pub enum RenderOutput<F> {
    Frame(F),
    CompletedWithoutFrame,
    Superseded,
}

/// Result of forwarding one actor event through the application emitter.
#[derive(Debug, Default)]
pub struct EmitResult {
    pub dispatch_us: u128,
    pub failed: bool,
    pub completed_at: Option<Instant>,
}

/// One terminal record per render attempt. Mailbox entries replaced before an
/// attempt starts are represented by `coalesced_before_start`, never by noisy
/// synthetic records of their own.
#[derive(Debug)]
pub struct RenderTerminal {
    pub generation: u64,
    pub edit_id: u64,
    pub kind: RenderKind,
    pub coalesced_before_start: u64,
    pub submit_to_start_us: u128,
    pub backend_total_us: u128,
    pub emit_dispatch_us: u128,
    pub end_to_end_us: u128,
    pub cancel_requested_at_us: Option<u128>,
    pub cancel_observed_at_us: Option<u128>,
    pub operator_residue_us: u128,
    pub admission_decision: &'static str,
    pub outcome: RenderOutcome,
    pub backend: BackendTimings,
}

/// Staleness probe handed to the backend: `is_stale()` is true as soon as a
/// newer input (or an explicit invalidate/close) bumped the session
/// generation. Comparison is a relaxed atomic load — cheap enough to poll at
/// every seam.
pub struct CancelToken {
    current: Arc<AtomicU64>,
    mine: u64,
    edit_id: u64,
    kind: RenderKind,
    clock: Option<Arc<Instant>>,
    cancel_requested_at_us: Option<Arc<AtomicU64>>,
    observed_request_us: Arc<AtomicU64>,
    cancel_observed_at_us: Arc<AtomicU64>,
    closed: Arc<AtomicBool>,
}

impl CancelToken {
    /// Token over a supersede counter this module does not own, such as the
    /// develop navigation counter (one tick per photo swap,
    /// `develop_navigation`), so the legs of an open share `is_stale()` with the
    /// render path. The token only reads; the counter's owner bumps it.
    pub fn at(current: Arc<AtomicU64>, generation: u64) -> Self {
        Self {
            current,
            mine: generation,
            edit_id: generation,
            kind: RenderKind::Interactive,
            clock: None,
            cancel_requested_at_us: None,
            observed_request_us: Arc::new(AtomicU64::new(0)),
            cancel_observed_at_us: Arc::new(AtomicU64::new(0)),
            closed: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn is_stale(&self) -> bool {
        let stale = self.current.load(Ordering::Relaxed) != self.mine;
        if stale
            && let (Some(clock), Some(requested)) = (
                self.clock.as_deref(),
                self.cancel_requested_at_us.as_deref(),
            )
        {
            let request_us = requested.load(Ordering::Acquire);
            let observed_us = elapsed_us(clock);
            let _ = self.observed_request_us.compare_exchange(
                0,
                request_us,
                Ordering::AcqRel,
                Ordering::Acquire,
            );
            let _ = self.cancel_observed_at_us.compare_exchange(
                0,
                observed_us,
                Ordering::AcqRel,
                Ordering::Acquire,
            );
        }
        stale
    }

    /// The session itself is gone (closed, or its photo left): unlike
    /// [`Self::is_stale`], no newer submission to the same session raises it.
    /// Never true on a [`Self::at`] token.
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }

    /// The generation this render was started from (rides on the frame).
    pub fn generation(&self) -> u64 {
        self.mine
    }

    pub fn edit_id(&self) -> u64 {
        self.edit_id
    }

    pub fn kind(&self) -> RenderKind {
        self.kind
    }
}

/// What the session emits. Every event carries the generation it originated
/// from so the client can seatbelt-check ordering (inv. 5).
pub enum SessionEvent<F> {
    Frame {
        generation: u64,
        edit_id: u64,
        frame: F,
    },
    Error {
        generation: u64,
        message: String,
    },
    /// A deferred full-res refine just started (actor timer fired). The UI
    /// footer keys on this: the client does not request the pass itself.
    RefineStarted {
        generation: u64,
    },
}

/// Handle to a live render session. Owns the mailbox sender, the generation
/// counter and the loop task. Drop = close (cancel in-flight, loop winds down
/// on its own); [`RenderSession::close`] additionally awaits the loop.
pub struct RenderSession<B: RenderBackend> {
    backend: Arc<B>,
    tx: watch::Sender<Option<SubmittedState<B::State>>>,
    generation: Arc<AtomicU64>,
    next_edit_id: Arc<AtomicU64>,
    /// Edit id of the newest frame the loop emitted. A refine of the current
    /// edit is only that while the newest submitted edit is the one on screen.
    emitted_edit_id: Arc<AtomicU64>,
    clock: Arc<Instant>,
    cancel_requested_at_us: Arc<AtomicU64>,
    closed: Arc<AtomicBool>,
    invalidated: AtomicBool,
    task: Option<JoinHandle<()>>,
}

struct SubmittedState<S> {
    generation: u64,
    edit_id: u64,
    kind: RenderKind,
    submitted_at: Instant,
    state: Arc<S>,
    input: Arc<S>,
}

impl<S> Clone for SubmittedState<S> {
    fn clone(&self) -> Self {
        Self {
            generation: self.generation,
            edit_id: self.edit_id,
            kind: self.kind,
            submitted_at: self.submitted_at,
            state: self.state.clone(),
            input: self.input.clone(),
        }
    }
}

impl<B: RenderBackend> RenderSession<B> {
    /// Create the actor for one photo (inv. 1: one session per open photo).
    /// `on_event` is the frame/error emitter — the Tauri layer forwards it as
    /// an event to the JS client; tests capture it on a channel.
    pub fn open(
        backend: Arc<B>,
        on_event: impl Fn(SessionEvent<B::Frame>) -> EmitResult + Send + Sync + 'static,
        on_terminal: impl Fn(RenderTerminal) + Send + Sync + 'static,
    ) -> Self {
        let generation = Arc::new(AtomicU64::new(0));
        let emitted_edit_id = Arc::new(AtomicU64::new(0));
        let clock = Arc::new(Instant::now());
        let cancel_requested_at_us = Arc::new(AtomicU64::new(0));
        let closed = Arc::new(AtomicBool::new(false));
        let next_edit_id = Arc::new(AtomicU64::new(0));
        let (tx, rx) = watch::channel(None);
        let task = tokio::spawn(run_loop(
            backend.clone(),
            rx,
            generation.clone(),
            emitted_edit_id.clone(),
            clock.clone(),
            cancel_requested_at_us.clone(),
            closed.clone(),
            on_event,
            on_terminal,
        ));
        Self {
            backend,
            tx,
            generation,
            next_edit_id,
            emitted_edit_id,
            clock,
            cancel_requested_at_us,
            closed,
            invalidated: AtomicBool::new(false),
            task: Some(task),
        }
    }

    /// Publish a complete snapshot. Pixel changes bump the generation;
    /// duplicates keep the render and releases update its refinement policy.
    /// Earlier unread snapshots are coalesced away (inv. 3).
    pub fn set(&self, state: B::State) {
        self.submit(state, RenderKind::Interactive);
    }

    /// Publish the first photo snapshot as a one-shot provisional render. The
    /// backend may chain it to a reference-quality preview through its refine
    /// policy; later UI snapshots always enter through [`Self::set`].
    pub fn set_initial(&self, state: B::State) {
        self.submit(state, RenderKind::Provisional);
    }

    fn submit(&self, state: B::State, kind: RenderKind) {
        let submitted_at = Instant::now();
        // The mailbox write keeps the bump and slot swap atomic with respect to
        // concurrent set() calls, so a slot never pairs with a foreign
        // generation.
        self.tx.send_if_modified(|slot| {
            if !self.invalidated.swap(false, Ordering::SeqCst)
                && let Some(current) = slot.as_mut()
            {
                match self.backend.submission_change(&current.input, &state) {
                    SubmissionChange::Unchanged => {
                        redlnx_common::trace_event!(
                            "render_submission_unchanged",
                            "edit_id={}",
                            current.edit_id
                        );
                        return false;
                    }
                    SubmissionChange::Released => {
                        redlnx_common::trace_event!(
                            "render_submission_released",
                            "edit_id={}",
                            current.edit_id
                        );
                        current.state = Arc::new(state);
                        current.input = current.state.clone();
                        return true;
                    }
                    SubmissionChange::Render => {}
                }
            }
            self.cancel_requested_at_us
                .store(elapsed_us(&self.clock), Ordering::Release);
            let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
            let edit_id = self.next_edit_id.fetch_add(1, Ordering::SeqCst) + 1;
            let state = Arc::new(state);
            *slot = Some(SubmittedState {
                generation,
                edit_id,
                kind,
                submitted_at,
                input: state.clone(),
                state,
            });
            true
        });
    }

    /// Re-render the edit already on screen as a full pass, at the quality
    /// `refine` derives from its snapshot: the viewport asking another region
    /// or density of the same edit. It takes a new generation, so it
    /// supersedes an in-flight render like any submission (inv. 2, 5), but it
    /// keeps the edit id and runs no interactive frame first: its frame belongs
    /// with the base of that edit instead of replacing it, exactly like the
    /// timer-armed refine. `refine` receives the newest submitted snapshot and
    /// returns the snapshot to render, or `None` for nothing to refine.
    ///
    /// Refused (`false`) while the newest edit has not emitted a frame yet:
    /// that edit is still owed its own interactive frame and refine plan, and
    /// the latest-wins slot must not trade it for a refine (inv. 3).
    pub fn refine_current(&self, refine: impl FnOnce(&B::State) -> Option<B::State>) -> bool {
        let submitted_at = Instant::now();
        self.tx.send_if_modified(|slot| {
            let Some(current) = slot.as_ref() else {
                return false;
            };
            if current.edit_id != self.emitted_edit_id.load(Ordering::SeqCst) {
                return false;
            }
            let Some(state) = refine(&current.state) else {
                return false;
            };
            let edit_id = current.edit_id;
            let input = current.input.clone();
            self.cancel_requested_at_us
                .store(elapsed_us(&self.clock), Ordering::Release);
            let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
            *slot = Some(SubmittedState {
                generation,
                edit_id,
                kind: RenderKind::Full,
                submitted_at,
                state: Arc::new(state),
                input,
            });
            true
        })
    }

    /// Bump the generation WITHOUT publishing new state: kills any in-flight
    /// render at its next seam and drops its frame at the emit-gate. Used by
    /// session-mutating side calls (e.g. lens-profile override invalidating
    /// the cached bases) that are immediately followed by a `set`.
    pub fn invalidate(&self) {
        self.invalidated.store(true, Ordering::SeqCst);
        self.cancel_requested_at_us
            .store(elapsed_us(&self.clock), Ordering::Release);
        self.generation.fetch_add(1, Ordering::SeqCst);
    }

    /// Synchronous half of [`RenderSession::close`]: bump the generation (the
    /// in-flight render dies at its next seam) and drop the mailbox sender
    /// (the loop exits once that render returns). Returns the loop task so
    /// the caller can await the bounded wind-down.
    pub fn begin_close(mut self) -> Option<JoinHandle<()>> {
        self.closed.store(true, Ordering::SeqCst);
        self.invalidate();
        // The sender is swapped for a detached dummy because `Drop` forbids
        // moving the field out of `self`.
        drop(std::mem::replace(&mut self.tx, watch::channel(None).0));
        self.task.take()
    }

    /// Close the session (inv. 9): cancel the in-flight render cooperatively
    /// and WAIT for the loop to wind down — bounded by the time to the
    /// backend's next seam check.
    pub async fn close(self) {
        if let Some(task) = self.begin_close() {
            let _ = task.await;
        }
    }
}

impl<B: RenderBackend> Drop for RenderSession<B> {
    /// Non-awaited drop: still cancels the in-flight render (generation bump)
    /// and lets the loop wind down on its own once the sender drops. Prefer
    /// [`RenderSession::close`], which awaits the wind-down.
    fn drop(&mut self) {
        self.closed.store(true, Ordering::SeqCst);
        self.generation.fetch_add(1, Ordering::SeqCst);
    }
}

/// The actor loop: wait for a mailbox change → read the LATEST snapshot →
/// render (max 1 in flight, inv. 4) → emit through the gate (inv. 5) → if the
/// mailbox changed while rendering, go again immediately from the latest
/// state (coalescing by design, inv. 3); otherwise park on the mailbox.
///
/// **Full-res refine (actor-owned pacing)**: after an interactive frame is
/// emitted, the backend may plan a deferred full-res variant
/// ([`RenderBackend::refine_plan`]). The actor arms its own [`REFINE_IDLE_MS`]
/// timer and self-requests the refine when it fires. The timer is disarmed by
/// any new input, and a refine already running is superseded exactly like any
/// in-flight render (seam abort + emit-gate).
#[allow(clippy::too_many_arguments)]
async fn run_loop<B: RenderBackend>(
    backend: Arc<B>,
    mut rx: watch::Receiver<Option<SubmittedState<B::State>>>,
    generation: Arc<AtomicU64>,
    emitted_edit_id: Arc<AtomicU64>,
    clock: Arc<Instant>,
    cancel_requested_at_us: Arc<AtomicU64>,
    closed: Arc<AtomicBool>,
    on_event: impl Fn(SessionEvent<B::Frame>) -> EmitResult + Send + Sync + 'static,
    on_terminal: impl Fn(RenderTerminal) + Send + Sync + 'static,
) {
    // Armed deferred refine: the full-res snapshot to render when the timer
    // fires. Any new mailbox input disarms it (the next frame re-arms).
    let mut armed_refine: Option<(u64, RefineKind, u64, Arc<B::State>)> = None;
    let mut last_started_edit_id = 0;
    let mut completed: Option<(u64, u64, RenderKind, Arc<B::State>)> = None;
    loop {
        // Park: on the mailbox alone, or — with a refine armed — on
        // whichever of {new input, policy timer} comes first.
        let timer_fired = if armed_refine.is_some() {
            tokio::select! {
                changed = rx.changed() => {
                    if changed.is_err() {
                        return; // sender dropped = session closed
                    }
                    false
                }
                () = tokio::time::sleep(std::time::Duration::from_millis(
                    armed_refine
                        .as_ref()
                        .map_or(REFINE_IDLE_MS, |(_, kind, delay_ms, _)| match kind {
                            RefineKind::ReferencePreview => 0,
                            RefineKind::FullResolution => *delay_ms,
                            RefineKind::DenoisePlane => 0,
                        }),
                )) => true,
            }
        } else {
            if rx.changed().await.is_err() {
                return; // sender dropped = session closed
            }
            false
        };

        if timer_fired {
            // Race guard: an input that landed at the same instant as the
            // timer wins — drain the mailbox instead of refining a stale
            // snapshot at the newest generation.
            match rx.has_changed() {
                Ok(true) => {}
                Err(_) => return,
                Ok(false) => {
                    let (edit_id, refine_kind, _, state) =
                        armed_refine.take().expect("timer armed without a plan");
                    // The refine takes its own generation (inv. 2/5), claimed
                    // with a CAS: a racing `set` makes the CAS fail and the
                    // refine yields to the drain below. A later edit kills a
                    // claimed refine at its next seam like any render.
                    let seen = generation.load(Ordering::SeqCst);
                    if generation
                        .compare_exchange(seen, seen + 1, Ordering::SeqCst, Ordering::SeqCst)
                        .is_err()
                    {
                        continue;
                    }
                    let my_generation = seen + 1;
                    let submitted_at = Instant::now();
                    if refine_kind == RefineKind::FullResolution {
                        let _ = on_event(SessionEvent::RefineStarted {
                            generation: my_generation,
                        });
                    }
                    let refine_state = state.clone();
                    let emitted = render_once(
                        &backend,
                        RenderAttempt {
                            generation: my_generation,
                            edit_id,
                            kind: match refine_kind {
                                RefineKind::ReferencePreview => RenderKind::Reference,
                                RefineKind::FullResolution => RenderKind::Full,
                                RefineKind::DenoisePlane => RenderKind::DenoisePlane,
                            },
                            submitted_at,
                            coalesced_before_start: 0,
                            state,
                        },
                        &generation,
                        &emitted_edit_id,
                        &clock,
                        &cancel_requested_at_us,
                        &closed,
                        &on_event,
                        &on_terminal,
                    )
                    .await;
                    // A denoise-plane refine finalises the current tier and
                    // does not replace the idle full-resolution policy:
                    // re-plan from the emitted state, which can arm the
                    // delayed full pass on the enriched Bayer source.
                    if emitted {
                        let kind = match refine_kind {
                            RefineKind::ReferencePreview => RenderKind::Reference,
                            RefineKind::FullResolution => RenderKind::Full,
                            RefineKind::DenoisePlane => RenderKind::DenoisePlane,
                        };
                        completed = Some((my_generation, edit_id, kind, refine_state.clone()));
                        armed_refine = backend
                            .refine_plan(
                                &refine_state,
                                match refine_kind {
                                    RefineKind::ReferencePreview => RenderKind::Reference,
                                    RefineKind::FullResolution => RenderKind::Full,
                                    RefineKind::DenoisePlane => RenderKind::DenoisePlane,
                                },
                            )
                            .map(|plan| (edit_id, plan.kind, plan.delay_ms, Arc::new(plan.state)));
                    }
                    continue;
                }
            }
        }
        armed_refine = None; // new input disarms any pending refine

        loop {
            let Some(submitted) = rx.borrow_and_update().clone() else {
                break; // initial empty slot — nothing to render yet
            };
            armed_refine = None;
            if let Some((render_generation, edit_id, kind, rendered)) = &completed
                && *edit_id == submitted.edit_id
                && *render_generation >= submitted.generation
            {
                armed_refine = backend
                    .refine_after_release(&submitted.state, rendered, *kind)
                    .map(|plan| (*edit_id, plan.kind, plan.delay_ms, Arc::new(plan.state)));
                break;
            }
            let coalesced_before_start = submitted
                .edit_id
                .saturating_sub(last_started_edit_id)
                .saturating_sub(1);
            last_started_edit_id = submitted.edit_id;
            let emitted = render_once(
                &backend,
                RenderAttempt {
                    generation: submitted.generation,
                    edit_id: submitted.edit_id,
                    kind: submitted.kind,
                    submitted_at: submitted.submitted_at,
                    coalesced_before_start,
                    state: submitted.state.clone(),
                },
                &generation,
                &emitted_edit_id,
                &clock,
                &cancel_requested_at_us,
                &closed,
                &on_event,
                &on_terminal,
            )
            .await;
            // A frame that reached the client may warrant the deferred
            // full-res pass; the backend decides (non-drag, not already
            // full-res, photo bigger than the idle preview).
            if emitted {
                completed = Some((
                    submitted.generation,
                    submitted.edit_id,
                    submitted.kind,
                    submitted.state.clone(),
                ));
                armed_refine = backend
                    .refine_plan(&submitted.state, submitted.kind)
                    .map(|plan| {
                        (
                            submitted.edit_id,
                            plan.kind,
                            plan.delay_ms,
                            Arc::new(plan.state),
                        )
                    });
            }
            match rx.has_changed() {
                // Newer state landed while rendering: restart immediately
                // from the latest snapshot (inv. 4: never a second in-flight).
                Ok(true) => continue,
                Ok(false) => break, // caught up — park on the mailbox
                Err(_) => return,   // sender dropped mid-render = closed
            }
        }
    }
}

struct RenderAttempt<S> {
    generation: u64,
    edit_id: u64,
    kind: RenderKind,
    submitted_at: Instant,
    coalesced_before_start: u64,
    state: Arc<S>,
}

struct BackendRun<F> {
    result: Option<Result<RenderOutput<F>, String>>,
    timings: BackendTimings,
    submit_to_start_us: u128,
    backend_total_us: u128,
}

/// One render on the blocking thread + the emit-gate. `true` when a frame
/// passed the gate; `false` when the render was superseded, failed, or its
/// frame was dropped, or it completed without a frame.
#[allow(clippy::too_many_arguments)]
async fn render_once<B: RenderBackend>(
    backend: &Arc<B>,
    attempt: RenderAttempt<B::State>,
    generation: &Arc<AtomicU64>,
    emitted_edit_id: &AtomicU64,
    clock: &Arc<Instant>,
    cancel_requested_at_us: &Arc<AtomicU64>,
    closed: &Arc<AtomicBool>,
    on_event: &(impl Fn(SessionEvent<B::Frame>) -> EmitResult + Send + Sync + 'static),
    on_terminal: &(impl Fn(RenderTerminal) + Send + Sync + 'static),
) -> bool {
    let observed_request_us = Arc::new(AtomicU64::new(0));
    let cancel_observed_at_us = Arc::new(AtomicU64::new(0));
    let cancel = CancelToken {
        current: generation.clone(),
        mine: attempt.generation,
        edit_id: attempt.edit_id,
        kind: attempt.kind,
        clock: Some(clock.clone()),
        cancel_requested_at_us: Some(cancel_requested_at_us.clone()),
        observed_request_us: observed_request_us.clone(),
        cancel_observed_at_us: cancel_observed_at_us.clone(),
        closed: closed.clone(),
    };
    let render_backend = backend.clone();
    let submitted_at = attempt.submitted_at;
    let state = attempt.state;
    let result = tokio::task::spawn_blocking(move || {
        let started_at = Instant::now();
        let submit_to_start_us = started_at.duration_since(submitted_at).as_micros();
        if cancel.is_stale() {
            return BackendRun {
                result: None,
                timings: BackendTimings::not_started(),
                submit_to_start_us,
                backend_total_us: 0,
            };
        }
        let mut timings = BackendTimings::not_started();
        let backend_started_at = Instant::now();
        let result = render_backend.render(&state, &cancel, &mut timings);
        BackendRun {
            result: Some(result),
            timings,
            submit_to_start_us,
            backend_total_us: backend_started_at.elapsed().as_micros(),
        }
    })
    .await;

    let terminal = |outcome, run: BackendRun<B::Frame>, emit: EmitResult| {
        let completed_at = emit.completed_at.unwrap_or_else(Instant::now);
        let requested_us = observed_request_us.load(Ordering::Acquire);
        let observed_us = cancel_observed_at_us.load(Ordering::Acquire);
        let completed_us = elapsed_us(clock);
        on_terminal(RenderTerminal {
            generation: attempt.generation,
            edit_id: attempt.edit_id,
            kind: attempt.kind,
            coalesced_before_start: attempt.coalesced_before_start,
            submit_to_start_us: run.submit_to_start_us,
            backend_total_us: run.backend_total_us,
            emit_dispatch_us: emit.dispatch_us,
            end_to_end_us: completed_at.duration_since(submitted_at).as_micros(),
            cancel_requested_at_us: (requested_us != 0).then_some(requested_us as u128),
            cancel_observed_at_us: (observed_us != 0).then_some(observed_us as u128),
            operator_residue_us: if observed_us == 0 {
                0
            } else {
                completed_us.saturating_sub(observed_us) as u128
            },
            admission_decision: admission_decision(attempt.kind),
            outcome,
            backend: run.timings,
        });
    };

    match result {
        Ok(mut run) => {
            let run_result = run.result.take();
            match run_result {
                None => {
                    terminal(
                        RenderOutcome::SupersededBeforeBackend,
                        run,
                        EmitResult::default(),
                    );
                    false
                }
                Some(Ok(RenderOutput::Frame(frame))) => {
                    // Emit-gate (inv. 5): only a frame of the newest
                    // generation leaves the actor.
                    if generation.load(Ordering::SeqCst) == attempt.generation {
                        // The edit is on screen from the moment its frame can
                        // reach the client: a `refine_current` the client sends
                        // on receipt must find it, not race the emit's return.
                        let previous = emitted_edit_id.swap(attempt.edit_id, Ordering::SeqCst);
                        let emit = on_event(SessionEvent::Frame {
                            generation: attempt.generation,
                            edit_id: attempt.edit_id,
                            frame,
                        });
                        let emitted = !emit.failed;
                        if !emitted {
                            let _ = emitted_edit_id.compare_exchange(
                                attempt.edit_id,
                                previous,
                                Ordering::SeqCst,
                                Ordering::SeqCst,
                            );
                        }
                        terminal(
                            if emitted {
                                RenderOutcome::Emitted
                            } else {
                                RenderOutcome::Error
                            },
                            run,
                            emit,
                        );
                        emitted
                    } else {
                        terminal(RenderOutcome::DroppedAtEmitGate, run, EmitResult::default());
                        false
                    }
                }
                // Cooperative cancellation at a seam — superseded, not an
                // error: the newer render emits the next frame.
                Some(Ok(RenderOutput::Superseded)) => {
                    terminal(
                        RenderOutcome::SupersededInBackend,
                        run,
                        EmitResult::default(),
                    );
                    false
                }
                Some(Ok(RenderOutput::CompletedWithoutFrame)) => {
                    terminal(
                        RenderOutcome::CompletedWithoutFrame,
                        run,
                        EmitResult::default(),
                    );
                    false
                }
                // A failed render reports with its generation; the session
                // stays alive and keeps serving the mailbox (inv. 8).
                Some(Err(message)) => {
                    let emit = on_event(SessionEvent::Error {
                        generation: attempt.generation,
                        message,
                    });
                    terminal(RenderOutcome::Error, run, emit);
                    false
                }
            }
        }
        Err(join_error) => {
            let emit = on_event(SessionEvent::Error {
                generation: attempt.generation,
                message: format!("render task panicked: {join_error}"),
            });
            on_terminal(RenderTerminal {
                generation: attempt.generation,
                edit_id: attempt.edit_id,
                kind: attempt.kind,
                coalesced_before_start: attempt.coalesced_before_start,
                submit_to_start_us: submitted_at.elapsed().as_micros(),
                backend_total_us: 0,
                emit_dispatch_us: emit.dispatch_us,
                end_to_end_us: submitted_at.elapsed().as_micros(),
                cancel_requested_at_us: None,
                cancel_observed_at_us: None,
                operator_residue_us: 0,
                admission_decision: admission_decision(attempt.kind),
                outcome: RenderOutcome::Error,
                backend: BackendTimings::not_started(),
            });
            false
        }
    }
}

fn elapsed_us(clock: &Instant) -> u64 {
    clock.elapsed().as_micros().min(u64::MAX as u128) as u64 + 1
}

fn admission_decision(kind: RenderKind) -> &'static str {
    match kind {
        RenderKind::Provisional => "admitted-provisional",
        RenderKind::Interactive => "admitted-interactive",
        RenderKind::Reference => "admitted-reference",
        RenderKind::Full => "admitted-idle-refine",
        RenderKind::DenoisePlane => "admitted-refine-debt",
    }
}
