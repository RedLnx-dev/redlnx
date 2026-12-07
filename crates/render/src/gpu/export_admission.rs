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

// SPDX-License-Identifier: AGPL-3.0-only
//! Device admission of render runs. A run declares its need from
//! `resource_budget::need` and waits for that many MiB of a fixed VRAM part:
//! how many runs share the device is a count. Whole or bands is the device's
//! own figure, the same on every device ([`bands`]): a run goes whole when the
//! memory the driver reports free, less a fixed headroom, holds it once the
//! release worker let the idle caches go ([`room_for`]); otherwise, or past
//! the user's whole share of the device, it develops in bands. A run the
//! device refuses for memory anyway develops in bands too.

use redlnx_common::resource_budget::{self, Part, Permit, need};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

static ENABLED: AtomicBool = AtomicBool::new(true);
static NOTICES: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn set_enabled(enabled: bool) {
    ENABLED.store(enabled, Ordering::Relaxed);
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// MiB of a VRAM part, held while a photo's frame lives on the device, and
/// the room the device had for the photo before its first allocation.
pub struct Residency {
    permit: Permit,
    room: Option<u64>,
}

impl Residency {
    pub fn bytes(&self) -> u64 {
        self.permit.bytes()
    }

    /// [`bands`] for a run of `need` against the room [`Self::measure`]
    /// found.
    pub(crate) fn bands_for(&self, need: u64) -> Option<u64> {
        bands(need, self.room, self.bytes())
    }

    /// [`Self::bands_for`] without its trace line: what the photo's runs will
    /// decide, for a caller planning them, not deciding one.
    pub(crate) fn planned_bands(&self, need: u64) -> Option<u64> {
        band_budget_for(need, self.room, self.bytes())
    }

    /// Read the room for a photo needing `need` before it allocates anything
    /// on the device ([`room_for`]).
    pub(crate) fn measure(&mut self, need: u64) {
        self.room = room_for(need);
    }
}

/// The part an interactive run draws on: the editor's own when it fits there,
/// otherwise the render part, behind the exports.
pub fn interactive_part(need: u64) -> Part {
    let preview = resource_budget::vram(Part::Preview);
    let background = crate::admission_lane::current() == crate::admission_lane::Lane::Background;
    if !background && preview.fits(need) {
        Part::Preview
    } else {
        Part::Render
    }
}

/// The device part the current job holds, the render part first: a stage of
/// the job asks there, and is served from it (`resource_budget::Pool::acquire`).
pub(crate) fn job_part() -> Option<Part> {
    let job = resource_budget::Job::current()?;
    [Part::Render, Part::Preview]
        .into_iter()
        .find(|part| job.holds(resource_budget::vram(*part)))
}

/// Wait for `need` bytes of `part`. `None` = export GPU off, no device, or
/// `should_abort` fired while waiting.
pub fn enter(need: u64, part: Part, should_abort: impl Fn() -> bool) -> Option<Residency> {
    if !enabled() || super::context::current().is_none() {
        return None;
    }
    device_permit(need, part, should_abort)
}

/// [`enter`] for a device stage the export's GPU setting does not govern
/// (the sensor denoiser's inputs). Inside a job that holds memory of the part
/// (a photo's reservation on unified memory) nothing is waited for
/// (`resource_budget::Pool::acquire`). `None` = aborted.
pub(crate) fn device_permit(
    need: u64,
    part: Part,
    should_abort: impl Fn() -> bool,
) -> Option<Residency> {
    let pool = resource_budget::vram(part);
    let permit = if crate::admission_lane::current() == crate::admission_lane::Lane::Foreground {
        pool.acquire_first(need, should_abort)
    } else {
        pool.acquire(need, should_abort)
    }?;
    Some(Residency { permit, room: None })
}

/// What the device holds for a run of `need`: [`resource_budget::device_room`].
/// Short of `need`, the release worker lets every part's idle caches go (the
/// plane stash, transport pools, the editor's tiers, idle models) and the
/// room is read again, so only what freeing cannot make room for goes to
/// bands. The run waits for that pass only while the worker makes progress,
/// never on a lock. `None` while nothing reports the usage.
pub(crate) fn room_for(need: u64) -> Option<u64> {
    let room = resource_budget::device_room()?;
    if room >= need {
        return Some(room);
    }
    resource_budget::reclaim_device(need);
    // Dropped buffers return to the driver once the device is polled.
    if let Some(ctx) = super::context::current() {
        let _ = ctx.device.poll(wgpu::PollType::Poll);
    }
    let after = resource_budget::device_room()?;
    redlnx_common::trace_event!(
        "device_caches_released",
        "need_mib={} room_mib={} after_mib={}",
        need >> 20,
        room >> 20,
        after >> 20
    );
    Some(after)
}

/// Whole or bands for a run of `need`, on every device: `None` runs it
/// whole; `Some(budget)` develops it in bands of `budget` bytes. Bands past
/// the user's whole share of the device or past `room` ([`room_for`]); the
/// budget is that room, no more than the `granted` bytes.
pub(crate) fn bands(need: u64, room: Option<u64>, granted: u64) -> Option<u64> {
    let budget = band_budget_for(need, room, granted);
    redlnx_common::trace_event!(
        "admit",
        "kind=run need_mib={} room_mib={} granted_mib={} decision={}",
        need >> 20,
        room.map_or_else(|| "-".to_owned(), |room| (room >> 20).to_string()),
        granted >> 20,
        budget.map_or_else(
            || "whole".to_owned(),
            |budget| format!("bands budget_mib={}", budget >> 20)
        )
    );
    budget
}

fn band_budget_for(need: u64, room: Option<u64>, granted: u64) -> Option<u64> {
    (exceeds_share(need) || room.is_some_and(|room| room < need))
        .then(|| room.map_or(granted, |room| room.min(granted)))
}

/// Whether an interactive run of `need` is held whole by the part it draws on
/// and by `room`, the device's room its [`bands`] decision read
/// ([`room_for`]). Past either the device may refuse it for memory, which a
/// device that cannot spill does midway: the preview then keeps on the host
/// the pixels the run starts from. Its trace line is the short case: a run
/// that fits was logged whole by [`bands`].
pub(crate) fn fits_interactive(need: u64, room: Option<u64>) -> bool {
    let fits = resource_budget::vram(interactive_part(need)).fits(need)
        && room.is_none_or(|room| room >= need);
    if !fits {
        redlnx_common::trace_event!(
            "admit",
            "kind=interactive need_mib={} room_mib={} decision=short",
            need >> 20,
            room.map_or_else(|| "-".to_owned(), |room| (room >> 20).to_string())
        );
    }
    fits
}

/// Whether `need` passes the user's whole share of the device: no state of the
/// device holds the run whole within that share, so it goes straight to bands.
/// A smaller run goes whole first: where the device spills past its memory
/// the spill costs less than the bands' trips through the host (RTX 4070
/// 12 GB, Windows: the first 1:1 frame of a 61 MP photo took
/// 2.5 s with whole runs that spilled, 6.5 s in bands).
pub(crate) fn exceeds_share(need: u64) -> bool {
    let (_, share) = resource_budget::quota_bytes();
    share > 0 && need > share
}

/// The bytes the bands of a run take: its permit, no more than the device's
/// room ([`resource_budget::device_room`]).
pub(crate) fn band_budget(residency: &Residency) -> u64 {
    resource_budget::device_room().map_or(residency.bytes(), |room| room.min(residency.bytes()))
}

/// Record what the user must be told: a photo developed in bands, or a row the
/// device could not hold even in bands.
pub fn notice(message: String) {
    tracing::warn!(target: "redlnx_render::gpu", "{message}");
    NOTICES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(message);
}

/// The notices since the last call, for the caller that shows them.
pub fn take_notices() -> Vec<String> {
    std::mem::take(
        &mut *NOTICES
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    )
}

/// The device side of an export batch, for its log line.
pub fn report(source: Option<(u32, u32)>) -> String {
    if !enabled() {
        return "arm=cpu reason=setting".to_owned();
    }
    if super::context::current().is_none() {
        return "arm=cpu reason=no-context".to_owned();
    }
    let part = resource_budget::vram(Part::Render).capacity_bytes();
    let photo = source.map_or(0, |(width, height)| need::bytes(need::CHAIN, width, height));
    format!(
        "arm=gpu render_part_bytes={part} photo_need_bytes={photo} photos_on_device={} banded={}",
        part.checked_div(photo).unwrap_or(0).max(1),
        photo > part
    )
}
