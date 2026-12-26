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
//
// Point Color requests of the open develop session. The pick, the range view
// and the Skin Tone verdicts read the frozen pre-mask source the Masks row
// consumes, cut from the session's spatial checkpoint of the same edit (only
// the rows ahead of Masks run); the Range selection and its eyedropper read
// Point Color's output. The sources are kept until the edit upstream of
// Masks, the base or the session changes, so a pick or a Range drag costs no
// develop chain. The colour-mode switch reads the colour rows' input, and the
// Colorist wheel the Colorist's, from the same checkpoint, fitted on the
// device to a few pixels and not kept.

use std::path::Path;
use std::sync::Arc;

use redlnx_common::{DevelopSettings, Mask, NativePointColorSample};
use redlnx_engine::raster_store::RasterSnapshot;
use redlnx_render::operators::colour::{native_point_color, skin_match, skin_tone};
use redlnx_render::operators::geometry::project_grid;
use redlnx_render::operators::masks_semantic::{MaskRasterSource, SemanticMaskKind};
use redlnx_render::operators::{masks, orientation};
use redlnx_render::preview::{CutOutcome, PreviewCheckpoint};
use redlnx_render::{LinearImage, PointColorSeam, PreviewBase};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use super::manual_edit::{EditSession, MaskProducerStatus};
use super::render_session::{IDLE_MAX_DIM, crop_canvas, prepare_effective_preview_adjustments};
use crate::state::AppState;

const CONTEXT_CHANGED: &str = "photo or processing context changed during the request";

/// Long side of the range view handed to the viewer overlay.
const RANGE_MAP_LONG_SIDE: u32 = 1024;

pub(crate) struct PointColorSource {
    key: u64,
    seam: PointColorSeam,
    session_id: u64,
    revision: u64,
    max_dim: u32,
    base: Arc<PreviewBase>,
    image: Arc<LinearImage>,
    colours: Arc<LinearImage>,
}

impl PointColorSource {
    pub(crate) fn bytes(&self) -> usize {
        let colours = if Arc::ptr_eq(&self.image, &self.colours) {
            0
        } else {
            std::mem::size_of_val(self.colours.pixels.as_slice())
        };
        std::mem::size_of_val(self.image.pixels.as_slice()) + colours
    }
}

/// The edit a request belongs to, as the client publishes it to the render
/// session.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PointColorEdit {
    photo_path: String,
    pub(crate) adjustments: DevelopSettings,
    #[serde(default)]
    lr_seam_v1: bool,
    #[serde(default)]
    crop_tool: bool,
    #[serde(default)]
    crop_window: Option<[f32; 4]>,
}

struct Source {
    image: Arc<LinearImage>,
    /// What the Range selections read: Point Color's output, `image` itself
    /// when no row between them changes colours.
    colours: Arc<LinearImage>,
    base: Arc<PreviewBase>,
    adjustments: DevelopSettings,
    rasters: RasterSnapshot,
    session_id: u64,
    revision: u64,
}

fn tier_base(session: &EditSession, max_dim: u32) -> Option<&Arc<PreviewBase>> {
    if session.current_base_max_dim == Some(max_dim) {
        session.preview_base.as_ref()
    } else {
        session.derived_bases.get(max_dim)
    }
}

/// Idle tier first, then the closest smaller one, then the smallest larger.
fn tier_rank(max_dim: u32) -> u32 {
    if max_dim <= IDLE_MAX_DIM {
        IDLE_MAX_DIM - max_dim
    } else {
        max_dim
    }
}

fn lock_session<'a>(
    state: &'a AppState,
) -> Result<std::sync::MutexGuard<'a, Option<EditSession>>, String> {
    state
        .manual_edit
        .0
        .lock()
        .map_err(|_| "manual-edit session lock poisoned".to_string())
}

fn open_session<'a>(
    guard: &'a std::sync::MutexGuard<'_, Option<EditSession>>,
    photo_path: &str,
) -> Result<&'a EditSession, String> {
    let session = guard.as_ref().ok_or("no photo loaded")?;
    if session.photo_path != Path::new(photo_path) {
        return Err("point color request no longer matches the open photo".into());
    }
    Ok(session)
}

/// The same effective edit the render session develops for `edit`.
fn effective_adjustments(
    state: &AppState,
    edit: &PointColorEdit,
) -> Result<DevelopSettings, String> {
    let rendered_source = {
        let guard = lock_session(state)?;
        open_session(&guard, &edit.photo_path)?
            .frame
            .is_rendered_source()
    };
    let adjustments = if rendered_source {
        redlnx_render::nonraw::bind_source_adjustments(&edit.adjustments, true).into_owned()
    } else {
        edit.adjustments.clone()
    };
    let canvas = crop_canvas(edit.crop_tool, edit.crop_window);
    Ok(prepare_effective_preview_adjustments(&adjustments, edit.lr_seam_v1, canvas).0)
}

type TierCheckpoint = (u32, Arc<PreviewBase>, PreviewCheckpoint);

/// Where a cut of the edit hashed `ck_hash` starts: its resident spatial
/// checkpoint on the tier nearest the idle one, with that tier's base, and the
/// base a cut runs from without one.
fn cut_starts(
    session: &EditSession,
    ck_hash: u64,
) -> (Option<TierCheckpoint>, Option<(u32, Arc<PreviewBase>)>) {
    let checkpoint = session
        .checkpoint
        .iter()
        .filter(|(_, slot)| slot.params_hash == ck_hash && slot.checkpoint.is_available())
        .filter_map(|(max_dim, slot)| {
            Some((
                max_dim,
                tier_base(session, max_dim)?.clone(),
                slot.checkpoint.clone(),
            ))
        })
        .min_by_key(|(max_dim, ..)| tier_rank(*max_dim));
    let fallback = tier_base(session, IDLE_MAX_DIM)
        .map(|base| (IDLE_MAX_DIM, base.clone()))
        .or_else(|| Some((session.current_base_max_dim?, session.preview_base.clone()?)));
    (checkpoint, fallback)
}

/// A fitted cut of the develop chain: [`redlnx_render::render_colour_rows_source`]
/// or [`redlnx_render::render_colorist_source`].
pub(crate) type FittedCut = fn(
    Option<&PreviewCheckpoint>,
    &PreviewBase,
    &DevelopSettings,
    usize,
    &(dyn Fn() -> bool + Sync),
    &dyn MaskRasterSource,
) -> redlnx_render::Result<Option<LinearImage>>;

/// The open photo's colours as the colour rows read them under `edit`, at
/// most `count`.
pub(crate) fn colour_rows_colours(
    state: &AppState,
    edit: &PointColorEdit,
    count: usize,
) -> Result<Vec<[f32; 3]>, String> {
    fitted_colours(state, edit, count, redlnx_render::render_colour_rows_source)
        .map(|image| image.pixels)
}

/// The open photo's colours where `cut` ends the chain under `edit`, at most
/// `count`: the rows ahead run on the session's spatial checkpoint of the
/// edit, or from the base without one, and the frame comes back fitted to
/// `count` pixels.
pub(crate) fn fitted_colours(
    state: &AppState,
    edit: &PointColorEdit,
    count: usize,
    cut: FittedCut,
) -> Result<LinearImage, String> {
    let adjustments = effective_adjustments(state, edit)?;
    let ck_hash = redlnx_render::param_hash::checkpoint_params_hash(&adjustments);
    let (rasters, checkpoint, fallback) = {
        let guard = lock_session(state)?;
        let session = open_session(&guard, &edit.photo_path)?;
        let (checkpoint, fallback) = cut_starts(session, ck_hash);
        (session.raster_store.snapshot(), checkpoint, fallback)
    };
    let (checkpoint, base) = match (checkpoint, fallback) {
        (Some((_, base, checkpoint)), _) => (Some(checkpoint), base),
        (None, Some((_, base))) => (None, base),
        (None, None) => return Err("preview not ready".into()),
    };
    cut(
        checkpoint.as_ref(),
        &base,
        &adjustments,
        count,
        &|| false,
        &rasters,
    )
    .map_err(|error| format!("colour rows source failed: {error}"))?
    .ok_or_else(|| "colour rows source was superseded".to_string())
}

/// The frozen pre-mask source of `edit`, and the effective edit that cut it.
fn source(state: &AppState, edit: &PointColorEdit, seam: PointColorSeam) -> Result<Source, String> {
    let adjustments = effective_adjustments(state, edit)?;
    // Nothing at or after the seam reaches the source; the rest keys it.
    let key = redlnx_render::param_hash::tonescale_checkpoint_params_hash(&DevelopSettings {
        masks: Vec::new(),
        native_point_colors: if seam == PointColorSeam::Frame {
            Vec::new()
        } else {
            adjustments.native_point_colors.clone()
        },
        ..adjustments.clone()
    });
    let ck_hash = redlnx_render::param_hash::checkpoint_params_hash(&adjustments);

    let (session_id, revision, rasters, checkpoint, fallback) = {
        let guard = lock_session(state)?;
        let session = open_session(&guard, &edit.photo_path)?;
        let rasters = session.raster_store.snapshot();
        if let Some(cached) = session.point_color_source.as_ref().filter(|cached| {
            cached.key == key
                && cached.seam == seam
                && cached.session_id == session.session_id
                && cached.revision == session.checkpoint_context_revision
                && tier_base(session, cached.max_dim)
                    .is_some_and(|base| Arc::ptr_eq(base, &cached.base))
        }) {
            return Ok(Source {
                image: cached.image.clone(),
                colours: cached.colours.clone(),
                base: cached.base.clone(),
                adjustments,
                rasters,
                session_id: session.session_id,
                revision: session.checkpoint_context_revision,
            });
        }
        let (checkpoint, fallback) = cut_starts(session, ck_hash);
        (
            session.session_id,
            session.checkpoint_context_revision,
            rasters,
            checkpoint,
            fallback,
        )
    };

    let never = || false;
    let cut = |seam: PointColorSeam| -> Result<(u32, Arc<PreviewBase>, LinearImage), String> {
        if let Some((max_dim, base, checkpoint)) = &checkpoint {
            match redlnx_render::render_point_color_source_from_checkpoint(
                checkpoint,
                base,
                &adjustments,
                seam,
                &never,
                &rasters,
            )
            .map_err(|error| format!("point color source failed: {error}"))?
            {
                CutOutcome::Ready(image) => return Ok((*max_dim, base.clone(), image)),
                CutOutcome::Superseded | CutOutcome::DeviceLost => {}
            }
        }
        let (max_dim, base) = fallback.clone().ok_or("preview not ready")?;
        let image =
            redlnx_render::render_point_color_source(&base, &adjustments, seam, &never, &rasters)
                .map_err(|error| format!("point color source failed: {error}"))?
                .ok_or("point color source was superseded")?;
        Ok((max_dim, base, image))
    };
    let (max_dim, base, image) = cut(seam)?;
    let image = Arc::new(image);
    // The Range selection is a prefix of the same edit, on the same base.
    let colours = if seam == PointColorSeam::Masks
        && redlnx_render::op_table::selection_colours_differ(&adjustments)
    {
        let (_, colours_base, colours) = cut(PointColorSeam::Selection)?;
        if !Arc::ptr_eq(&colours_base, &base) {
            return Err(CONTEXT_CHANGED.into());
        }
        Arc::new(colours)
    } else {
        image.clone()
    };

    let mut guard = lock_session(state)?;
    let session = guard.as_mut().ok_or("no photo loaded")?;
    if session.session_id != session_id || session.checkpoint_context_revision != revision {
        return Err(CONTEXT_CHANGED.into());
    }
    session.point_color_source = Some(PointColorSource {
        key,
        seam,
        session_id,
        revision,
        max_dim,
        base: base.clone(),
        image: image.clone(),
        colours: colours.clone(),
    });
    session.enforce_cache_budget();
    Ok(Source {
        image,
        colours,
        base,
        adjustments,
        rasters,
        session_id,
        revision,
    })
}

/// Run `work` on the frozen source of `edit`. A base or raster swap while it
/// runs (the open photo settling, a refine tier) re-runs it on the new
/// source instead of failing the request.
fn on_current_source<T>(
    state: &AppState,
    edit: &PointColorEdit,
    seam: PointColorSeam,
    work: impl Fn(&Source) -> Result<T, String>,
) -> Result<T, String> {
    let mut attempts = 0;
    loop {
        attempts += 1;
        let outcome = source(state, edit, seam).and_then(|source| {
            let value = work(&source)?;
            let guard = lock_session(state)?;
            let current = guard.as_ref().is_some_and(|session| {
                session.session_id == source.session_id
                    && session.checkpoint_context_revision == source.revision
            });
            if current {
                Ok(value)
            } else {
                Err(CONTEXT_CHANGED.into())
            }
        });
        match outcome {
            Err(error) if error == CONTEXT_CHANGED && attempts < 4 => continue,
            other => return other,
        }
    }
}

fn has_mask(masks: &[Mask], id: &str) -> bool {
    masks.iter().any(|mask| {
        let (own, children) = match mask {
            Mask::Radial(m) => (&m.id, None),
            Mask::Linear(m) => (&m.id, None),
            Mask::Brush(m) => (&m.id, None),
            Mask::Range(m) => (&m.id, None),
            Mask::DepthRange(m) => (&m.id, None),
            Mask::Subject(m) => (&m.id, None),
            Mask::Sky(m) => (&m.id, None),
            Mask::Background(m) => (&m.id, None),
            Mask::Combined(m) => (&m.id, Some(&m.components)),
        };
        own == id || children.is_some_and(|children| has_mask(children, id))
    })
}

/// A request names a mask for a local sample; none is the frame-wide row.
fn seam_for(mask_id: Option<&str>, masks: &[Mask]) -> Result<PointColorSeam, String> {
    match mask_id {
        None => Ok(PointColorSeam::Frame),
        Some(id) if has_mask(masks, id) => Ok(PointColorSeam::Masks),
        Some(_) => Err("point color request does not match an open mask".into()),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativePointColorPick {
    pub sample_rgb: [f32; 3],
    pub display_srgb: [u8; 3],
    /// The selection bars a fresh pick of this colour starts with.
    pub bars: redlnx_common::PointColorBars,
}

/// Sample the pre-mask source under a display coordinate; with `selection`,
/// the colours the mask's Range selection reads.
#[tauri::command]
pub async fn pick_native_point_color(
    app: AppHandle,
    x: f64,
    y: f64,
    mask_id: Option<String>,
    selection: Option<bool>,
    edit: PointColorEdit,
) -> Result<NativePointColorPick, String> {
    let seam = seam_for(mask_id.as_deref(), &edit.adjustments.masks)?;
    if !x.is_finite() || !y.is_finite() {
        return Err("point color coordinate is not finite".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let state = state.inner();
        let pick = on_current_source(state, &edit, seam, |source| {
            redlnx_render::sample_point_color_source(
                if selection == Some(true) {
                    &source.colours
                } else {
                    &source.image
                },
                source.base.orientation_for(&source.adjustments.transform),
                &source.adjustments,
                x,
                y,
            )
            .map_err(|error| format!("point color sample failed: {error}"))
        })?;
        Ok(NativePointColorPick {
            sample_rgb: pick.sample_rgb,
            display_srgb: pick.display_srgb,
            bars: native_point_color::default_bars(pick.sample_rgb),
        })
    })
    .await
    .map_err(|error| format!("point color task panicked: {error}"))?
}

/// The relative depth under a display coordinate, from the depth map a Depth
/// Range mask names by `depth_ref`.
#[tauri::command]
pub async fn pick_depth(
    app: AppHandle,
    x: f64,
    y: f64,
    depth_ref: String,
    edit: PointColorEdit,
) -> Result<f32, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        on_current_source(state.inner(), &edit, PointColorSeam::Frame, |source| {
            let raster = source
                .rasters
                .raster(&depth_ref, SemanticMaskKind::Depth)
                .ok_or("the depth map is not ready")?;
            redlnx_render::sample_depth_source(
                raster,
                &source.image,
                source.base.orientation_for(&source.adjustments.transform),
                &source.adjustments,
                x,
                y,
            )
            .map_err(|error| format!("depth sample failed: {error}"))
        })
    })
    .await
    .map_err(|error| format!("depth sample task panicked: {error}"))?
}

/// Scene-linear Rec.2020 colours as the open photo's display tail shows
/// them, as sRGB bytes. The tail runs without its local tone levers: a chart
/// has no neighbourhood for them to read. Plain encoding when no settled frame
/// or no device is at hand.
fn display_bytes(state: &AppState, colors: &[[f32; 3]]) -> Vec<[u8; 3]> {
    #[cfg(feature = "gpu")]
    if let Some(bytes) = display_tail_bytes(state, colors) {
        return bytes;
    }
    #[cfg(not(feature = "gpu"))]
    let _ = state;
    colors
        .iter()
        .copied()
        .map(native_point_color::plain_srgb8)
        .collect()
}

#[cfg(feature = "gpu")]
fn display_tail_bytes(state: &AppState, colors: &[[f32; 3]]) -> Option<Vec<[u8; 3]>> {
    const ROW: usize = 256;
    let recipe = lock_session(state)
        .ok()?
        .as_ref()?
        .settled_display
        .clone()?;
    let adjustments = DevelopSettings {
        highlights: 0,
        shadows: 0,
        whites: 0,
        blacks: 0,
        chroma_contrast: 0,
        tonal_zones: Default::default(),
        masks: Vec::new(),
        ..recipe.adjustments
    };
    let width = colors.len().clamp(1, ROW);
    let height = colors.len().div_ceil(ROW).max(1);
    let mut pixels = colors.to_vec();
    pixels.resize(width * height, [0.0; 3]);
    let image = LinearImage {
        width: width as u32,
        height: height as u32,
        pixels,
    };
    let key = redlnx_render::presenter::PreviewFrameKey::full(
        String::new(),
        0,
        0,
        redlnx_render::presenter::PreviewTier::Progressive2048,
        image.width,
        image.height,
    );
    let frame = redlnx_render::pipeline::render_display_terminal(
        &image,
        &adjustments,
        &recipe.post_luts,
        redlnx_render::color::OutputProfile::Srgb,
        None,
        key,
        &|| false,
    )?
    .into_presented()?;
    let gpu = redlnx_render::gpu::context::current()?;
    let mut shown = LinearImage {
        width: image.width,
        height: image.height,
        pixels: vec![[0.0; 3]; image.pixels.len()],
    };
    frame.image().download_into(&gpu, &mut shown).ok()?;
    let bytes = redlnx_render::pipeline::to_srgb_u8(&shown).into_raw();
    Some(
        bytes
            .as_chunks::<3>()
            .0
            .iter()
            .take(colors.len())
            .map(|rgb| [rgb[0], rgb[1], rgb[2]])
            .collect(),
    )
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PointColorChartDto {
    lch: [f32; 3],
    chroma_max: f32,
    lightness_max: f32,
    swatch: [u8; 3],
    edited: [u8; 3],
    hue_ramp: Vec<[u8; 3]>,
    saturation_ramp: Vec<[u8; 3]>,
    brightness_ramp: Vec<[u8; 3]>,
    hue_track: Vec<[u8; 3]>,
    chroma_track: Vec<[u8; 3]>,
    lightness_track: Vec<[u8; 3]>,
    hue_span: f32,
    range_scale: f32,
    /// The bars a sample without any starts from when first shaped.
    default_bars: redlnx_common::PointColorBars,
}

/// The sample's coordinates, swatches and slider ramps, in the photo's
/// display colours. No image is read: cheap enough to follow a drag.
#[tauri::command]
pub async fn point_color_chart(
    app: AppHandle,
    sample: NativePointColorSample,
) -> Result<PointColorChartDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let chart = native_point_color::chart(&sample).ok_or("point color sample is not finite")?;
        let lists = [
            &chart.hue_ramp,
            &chart.saturation_ramp,
            &chart.brightness_ramp,
            &chart.hue_track,
            &chart.chroma_track,
            &chart.lightness_track,
        ];
        let mut colors = vec![chart.swatch, chart.edited];
        lists.iter().for_each(|list| colors.extend_from_slice(list));
        let shown = display_bytes(state.inner(), &colors);
        let mut from = 2;
        let mut rest = lists.iter().map(|list| {
            let part = shown[from..from + list.len()].to_vec();
            from += list.len();
            part
        });
        Ok(PointColorChartDto {
            lch: chart.lch,
            chroma_max: chart.chroma_max,
            lightness_max: chart.lightness_max,
            swatch: shown[0],
            edited: shown[1],
            hue_ramp: rest.next().unwrap_or_default(),
            saturation_ramp: rest.next().unwrap_or_default(),
            brightness_ramp: rest.next().unwrap_or_default(),
            hue_track: rest.next().unwrap_or_default(),
            chroma_track: rest.next().unwrap_or_default(),
            lightness_track: rest.next().unwrap_or_default(),
            hue_span: native_point_color::HUE_TRACK_SPAN,
            range_scale: chart.range_scale,
            default_bars: native_point_color::default_bars(sample.sample_rgb),
        })
    })
    .await
    .map_err(|error| format!("point color task panicked: {error}"))?
}

/// The colour field and lightness strip of the sample's selection, in the
/// photo's display colours, packed as `[field w, field h, strip h]` u16 LE,
/// then field RGB, field weight, strip RGB and strip weight bytes.
#[tauri::command]
pub async fn point_color_field(
    app: AppHandle,
    sample: NativePointColorSample,
) -> Result<tauri::ipc::Response, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let chart = native_point_color::chart(&sample).ok_or("point color sample is not finite")?;
        let (field, strip) = (&chart.field, &chart.strip);
        let colors = [field.rgb.as_slice(), strip.rgb.as_slice()].concat();
        let shown = display_bytes(state.inner(), &colors);
        let (field_rgb, strip_rgb) = shown.split_at(field.rgb.len());
        let mut bytes =
            Vec::with_capacity(6 + shown.len() * 3 + field.weight.len() + strip.weight.len());
        for value in [field.width, field.height, strip.height] {
            bytes.extend_from_slice(&(value as u16).to_le_bytes());
        }
        bytes.extend(field_rgb.iter().flatten());
        bytes.extend_from_slice(&field.weight);
        bytes.extend(strip_rgb.iter().flatten());
        bytes.extend_from_slice(&strip.weight);
        Ok(tauri::ipc::Response::new(bytes))
    })
    .await
    .map_err(|error| format!("point color task panicked: {error}"))?
}

/// Box-average a `width x height` plane down to `long` on its long side.
fn shrink(plane: &[f32], width: u32, height: u32, long: u32) -> (Vec<f32>, u32, u32) {
    let factor = width.max(height).div_ceil(long).max(1);
    if factor == 1 {
        return (plane.to_vec(), width, height);
    }
    let (out_w, out_h) = (width.div_ceil(factor), height.div_ceil(factor));
    let mut out = vec![0.0; (out_w * out_h) as usize];
    for oy in 0..out_h {
        for ox in 0..out_w {
            let (mut sum, mut count) = (0.0, 0.0);
            for y in oy * factor..((oy + 1) * factor).min(height) {
                for x in ox * factor..((ox + 1) * factor).min(width) {
                    sum += plane[(y * width + x) as usize];
                    count += 1.0;
                }
            }
            out[(oy * out_w + ox) as usize] = sum / count;
        }
    }
    (out, out_w, out_h)
}

/// The range view on the viewer: where the sample acts inside its mask, and
/// the source's lightness for the parts it leaves, both in the displayed
/// geometry. Packed as `[width, height]` u32 LE, then weight and lightness
/// bytes.
#[tauri::command]
pub async fn point_color_range_map(
    app: AppHandle,
    mask_id: Option<String>,
    sample: NativePointColorSample,
    edit: PointColorEdit,
) -> Result<tauri::ipc::Response, String> {
    let seam = seam_for(mask_id.as_deref(), &edit.adjustments.masks)?;
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let state = state.inner();
        let bytes = on_current_source(state, &edit, seam, |source| {
            let image = &source.image;
            let weights = match mask_id.as_deref() {
                Some(mask_id) => masks::point_color_range_weights(
                    (image, &source.colours),
                    &source.adjustments.masks,
                    mask_id,
                    &sample,
                    &source.rasters,
                    source.base.orientation_for(&source.adjustments.transform),
                )
                .ok_or("the mask selection is not available yet")?,
                None => native_point_color::range_weights(
                    image,
                    &vec![1.0; image.pixels.len()],
                    native_point_color::selection(&sample)
                        .ok_or("point color sample is not finite")?,
                ),
            };
            range_view_bytes(source, &weights)
        })?;
        Ok(tauri::ipc::Response::new(bytes))
    })
    .await
    .map_err(|error| format!("point color task panicked: {error}"))?
}

/// The range view of a mask's own selection, a top-level mask or a component:
/// what it takes keeps the photo, packed like [`point_color_range_map`].
#[tauri::command]
pub async fn mask_selection_map(
    app: AppHandle,
    mask_id: String,
    edit: PointColorEdit,
) -> Result<tauri::ipc::Response, String> {
    let seam = seam_for(Some(&mask_id), &edit.adjustments.masks)?;
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let bytes = on_current_source(state.inner(), &edit, seam, |source| {
            let weights = masks::mask_selection_weights(
                (&source.image, &source.colours),
                &source.adjustments.masks,
                &mask_id,
                &source.rasters,
                source.base.orientation_for(&source.adjustments.transform),
            )
            .ok_or("the mask selection is not available yet")?;
            range_view_bytes(source, &weights)
        })?;
        Ok(tauri::ipc::Response::new(bytes))
    })
    .await
    .map_err(|error| format!("mask selection task panicked: {error}"))?
}

/// `weights` and the source's lightness in the displayed geometry, packed as
/// `[width, height]` u32 LE, then weight and lightness bytes.
fn range_view_bytes(source: &Source, weights: &[f32]) -> Result<Vec<u8>, String> {
    let image = &source.image;
    let lightness = image
        .pixels
        .iter()
        .map(|pixel| {
            if pixel.iter().all(|value| value.is_finite()) {
                redlnx_render::oklab::linear_rgb_to_oklab(pixel[0], pixel[1], pixel[2])[0]
            } else {
                0.0
            }
        })
        .collect::<Vec<_>>();
    let (weights, width, height) = shrink(weights, image.width, image.height, RANGE_MAP_LONG_SIDE);
    let (lightness, _, _) = shrink(&lightness, image.width, image.height, RANGE_MAP_LONG_SIDE);
    // Structure, not exposure: the frame's bright end reads as near white.
    let mut sorted = lightness.clone();
    let p99 = (sorted.len() * 99 / 100).min(sorted.len().saturating_sub(1));
    let white = sorted
        .select_nth_unstable_by(p99, f32::total_cmp)
        .1
        .max(1e-3);
    let to_bytes = |plane: &[f32], scale: f32| {
        plane
            .iter()
            .map(|value| ((value / scale).clamp(0.0, 1.0) * 255.0).round() as u8)
            .collect::<Vec<_>>()
    };
    let project = |mut plane: Vec<u8>| {
        let (mut w, mut h) = (width, height);
        orientation::apply_to_grid(
            &mut plane,
            &mut w,
            &mut h,
            source
                .base
                .orientation_for(&source.adjustments.transform)
                .unwrap_or(1),
        );
        project_grid(plane, w, h, &source.adjustments.transform)
            .ok_or_else(|| "invalid range view geometry".to_string())
    };
    let weights = project(to_bytes(&weights, 1.0))?;
    let lightness = project(to_bytes(&lightness, white))?;
    let mut bytes = Vec::with_capacity(8 + weights.weights.len() * 2);
    bytes.extend_from_slice(&weights.width.to_le_bytes());
    bytes.extend_from_slice(&weights.height.to_le_bytes());
    bytes.extend_from_slice(&weights.weights);
    bytes.extend_from_slice(&lightness.weights);
    Ok(bytes)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkinToneStatus {
    /// `waiting` | `no-selection` | `insufficient` | `creative-light` |
    /// `neutral` | `ready` | `applied`.
    status: &'static str,
    /// Rotation the current amount applies, degrees.
    rotation_deg: f32,
    /// Rotation the full amount would apply, degrees.
    full_rotation_deg: f32,
    deviation_deg: f32,
    skin_fraction: f32,
}

/// What Skin Tone decides for the mask, or for one of its native samples:
/// the operator's own analysis on the candidate it corrects.
#[tauri::command]
pub async fn skin_tone_status(
    app: AppHandle,
    mask_id: String,
    sample_id: Option<String>,
    edit: PointColorEdit,
) -> Result<SkinToneStatus, String> {
    if !has_mask(&edit.adjustments.masks, &mask_id) {
        return Err("skin tone request does not match an open mask".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let state = state.inner();
        let waiting = {
            let guard = lock_session(state)?;
            let session = open_session(&guard, &edit.photo_path)?;
            matches!(
                *session
                    .mask_producer_status
                    .lock()
                    .map_err(|_| "mask producer status lock poisoned")?,
                MaskProducerStatus::NotStarted | MaskProducerStatus::InFlight
            )
        };
        on_current_source(state, &edit, PointColorSeam::Masks, |source| {
            let mask = source
                .adjustments
                .masks
                .iter()
                .find(|mask| has_mask(std::slice::from_ref(mask), &mask_id))
                .ok_or("skin tone request does not match an open mask")?;
            let adjustments = match mask {
                Mask::Radial(m) => &m.adjustments,
                Mask::Linear(m) => &m.adjustments,
                Mask::Brush(m) => &m.adjustments,
                Mask::Range(m) => &m.adjustments,
                Mask::DepthRange(m) => &m.adjustments,
                Mask::Subject(m) => &m.adjustments,
                Mask::Sky(m) => &m.adjustments,
                Mask::Background(m) => &m.adjustments,
                Mask::Combined(m) => &m.adjustments,
            };
            let sample = match sample_id.as_deref() {
                Some(id) => Some(
                    adjustments
                        .native_point_colors
                        .iter()
                        .find(|sample| sample.id == id)
                        .ok_or("point color sample no longer exists")?,
                ),
                None => None,
            };
            let amount = sample.map_or(adjustments.skin_tone, |sample| {
                if sample.enabled {
                    sample.skin_tone
                } else {
                    0.0
                }
            });
            let analysis = masks::skin_tone_analysis(
                (&source.image, &source.colours),
                &source.adjustments.masks,
                &mask_id,
                sample,
                &source.rasters,
                source.base.orientation_for(&source.adjustments.transform),
                redlnx_render::operators::detail::DetailScale::from_factor(
                    source.base.detail_scale,
                ),
            );
            let Some(analysis) = analysis else {
                return Ok(SkinToneStatus {
                    status: if waiting { "waiting" } else { "no-selection" },
                    rotation_deg: 0.0,
                    full_rotation_deg: 0.0,
                    deviation_deg: 0.0,
                    skin_fraction: 0.0,
                });
            };
            let rotation_deg = skin_tone::planned_rotation_deg(&analysis, amount);
            let full_rotation_deg = skin_tone::planned_rotation_deg(&analysis, 100.0);
            // A Retouch fix selects the face parser's skin: skin it cannot
            // read there, or a turn at its limit, is a cast on the photo.
            let cast = adjustments.retouch && sample.is_none();
            let selected = || {
                masks::mask_selection_weights(
                    (&source.image, &source.colours),
                    &source.adjustments.masks,
                    &mask_id,
                    &source.rasters,
                    source.base.orientation_for(&source.adjustments.transform),
                )
                .map_or(0, |weights| {
                    weights
                        .iter()
                        .filter(|weight| **weight >= skin_tone::MASK_MEMBERSHIP_FLOOR)
                        .count()
                })
            };
            use skin_tone::SkinToneVerdict::{AbstainedCreativeLight, InsufficientSkin, Ready};
            let status = match analysis.verdict {
                InsufficientSkin if cast && selected() >= skin_tone::MIN_SKIN_SAMPLES => "cast",
                AbstainedCreativeLight if cast => "cast",
                InsufficientSkin => "insufficient",
                AbstainedCreativeLight => "creative-light",
                Ready if full_rotation_deg == 0.0 => "neutral",
                Ready
                    if rotation_deg != 0.0
                        && cast
                        && full_rotation_deg.abs() >= skin_tone::MAX_ROTATION_DEG =>
                {
                    "limit"
                }
                Ready if rotation_deg != 0.0 => "applied",
                Ready => "ready",
            };
            Ok(SkinToneStatus {
                status,
                rotation_deg,
                full_rotation_deg,
                deviation_deg: analysis.deviation_deg,
                skin_fraction: analysis.skin_fraction,
            })
        })
    })
    .await
    .map_err(|error| format!("skin tone task panicked: {error}"))?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkinMatchStatus {
    /// `waiting` | `no-selection` | `no-target` | `target-insufficient` |
    /// `target-creative-light` | `insufficient` | `creative-light` |
    /// `neutral` | `ready` | `applied`.
    status: &'static str,
}

/// What the skin match decides for the mask: the operator's own medians of
/// its target mask's skin and of its selection, on the frozen pre-mask source.
#[tauri::command]
pub async fn skin_match_status(
    app: AppHandle,
    mask_id: String,
    edit: PointColorEdit,
) -> Result<SkinMatchStatus, String> {
    const NO_MASK: &str = "skin match request does not match an open mask";
    let masks = &edit.adjustments.masks;
    let (skin_match, retouch) = masks
        .iter()
        .find(|mask| redlnx_common::mask_codec::mask_id(mask) == mask_id)
        .ok_or(NO_MASK)
        .map(|mask| {
            let adjustments = redlnx_common::mask_codec::mask_adjustments(mask);
            (adjustments.skin_match.clone(), adjustments.retouch)
        })?;
    let Some(skin_match) = skin_match.filter(|skin_match| {
        skin_match.target_mask != mask_id
            && masks
                .iter()
                .any(|mask| redlnx_common::mask_codec::mask_id(mask) == skin_match.target_mask)
    }) else {
        return Ok(SkinMatchStatus {
            status: "no-target",
        });
    };
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let state = state.inner();
        let waiting = {
            let guard = lock_session(state)?;
            let session = open_session(&guard, &edit.photo_path)?;
            matches!(
                *session
                    .mask_producer_status
                    .lock()
                    .map_err(|_| "mask producer status lock poisoned")?,
                MaskProducerStatus::NotStarted | MaskProducerStatus::InFlight
            )
        };
        on_current_source(state, &edit, PointColorSeam::Masks, |source| {
            let analyses = masks::skin_match_analyses(
                (&source.image, &source.colours),
                &source.adjustments.masks,
                &mask_id,
                &source.rasters,
                source.base.orientation_for(&source.adjustments.transform),
                redlnx_render::operators::detail::DetailScale::from_factor(
                    source.base.detail_scale,
                ),
            );
            use skin_tone::SkinToneVerdict::{AbstainedCreativeLight, InsufficientSkin, Ready};
            let status = match analyses {
                None | Some((_, None)) if waiting => "waiting",
                None | Some((_, None)) => "no-selection",
                Some((skin, Some(target))) => match (target.verdict, skin.verdict) {
                    // Retouch's good skin is the face parser's skin: unread,
                    // it is a cast on the photo.
                    (InsufficientSkin | AbstainedCreativeLight, _) if retouch => "cast",
                    (InsufficientSkin, _) => "target-insufficient",
                    (AbstainedCreativeLight, _) => "target-creative-light",
                    (Ready, InsufficientSkin) => "insufficient",
                    (Ready, AbstainedCreativeLight) => "creative-light",
                    (Ready, Ready) => {
                        let target = target.median;
                        let full = skin_match::SkinMatchParams {
                            target,
                            shares: [1.0; 3],
                        };
                        let engaged = skin_match::resolve(Some(&skin_match)).and_then(|shares| {
                            skin_match::planned(
                                &skin,
                                &skin_match::SkinMatchParams { target, shares },
                            )
                        });
                        match (skin_match::planned(&skin, &full), engaged) {
                            (None, _) => "neutral",
                            (Some(_), Some(_)) => "applied",
                            (Some(_), None) => "ready",
                        }
                    }
                },
            };
            Ok(SkinMatchStatus { status })
        })
    })
    .await
    .map_err(|error| format!("skin match task panicked: {error}"))?
}
