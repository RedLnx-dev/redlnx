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
//

//! The readings of a photographed or scanned film negative: whether the photo
//! is one, the whole inversion off its frame, the clear film's colour under the
//! loupe, the picture inside the film border and the densities behind the
//! levels. Each runs when the editor asks; the editor writes them into the
//! develop, and the render never measures.

use std::collections::HashMap;
use std::path::Path;

use redlnx_app::governor::{JobKind, governor};
use redlnx_common::{DevelopSettings, FilmNegativeSettings, FilmNegativeStock};
use redlnx_engine::auto_crop::{FilmCrop, film_crop};
use redlnx_engine::manual_white_balance::inversion_input;
use redlnx_render::PreviewBase;
use redlnx_render::operators::basic::film_negative::{self, FilmNegativeScope, FilmReading};
use serde::Serialize;
use tauri::State;

use super::manual_edit::{LoupePick, base_still_current, inversion_patch, read_picked_patch};
use super::mood::MoodEnv;
use crate::state::AppState;

/// Long side the film is read at: the grain averages out, and with it the
/// difference between a small scan and a large one.
const READING_SIZE: u32 = 1024;

#[derive(Serialize)]
pub struct FilmBasePick {
    base: [f32; 3],
}

/// The colour of the clear film under the loupe, at the point
/// `pick_wb_sample` reads.
#[tauri::command]
pub async fn film_negative_pick_base(
    state: State<'_, AppState>,
    x: f64,
    y: f64,
    photo_path: String,
    adjustments: DevelopSettings,
    frame_generation: Option<String>,
    frame_coherence_id: Option<String>,
) -> Result<FilmBasePick, String> {
    let pick = LoupePick {
        x,
        y,
        photo_path,
        frame_generation,
        frame_coherence_id,
    };
    read_picked_patch(&state, pick, adjustments, |source, base, adjustments| {
        let base = inversion_patch(source, base, adjustments)?;
        if base.iter().any(|channel| *channel <= 0.0) {
            return Err("film base sample is too dark".into());
        }
        Ok(FilmBasePick { base })
    })
    .await
}

/// What `read` finds on the open photo's base, off the main thread; an error
/// when the photo or its base changed before the answer.
async fn read_open_base<T: Send + 'static>(
    state: &AppState,
    photo_path: &str,
    read: impl FnOnce(&PreviewBase) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let (base, session_id, revision) = {
        let guard = state
            .manual_edit
            .0
            .lock()
            .map_err(|_| "manual-edit session lock poisoned")?;
        let session = guard.as_ref().ok_or("no photo loaded")?;
        if session.photo_path != Path::new(photo_path) {
            return Err("photo changed".into());
        }
        let base = super::mask_producer::session_base(session).ok_or("preview not ready")?;
        (
            base.clone(),
            session.session_id,
            session.checkpoint_context_revision,
        )
    };
    let requested_base = base.clone();
    let found = tauri::async_runtime::spawn_blocking(move || read(&base))
        .await
        .map_err(|error| format!("film negative reading failed: {error}"))??;
    if !base_still_current(state, session_id, revision, &requested_base)? {
        return Err("photo or processing context changed during the film negative reading".into());
    }
    Ok(found)
}

/// The film the open photo is a negative of, `None` when it is not one.
#[tauri::command]
pub async fn film_negative_detect(
    state: State<'_, AppState>,
    photo_path: String,
) -> Result<Option<FilmNegativeStock>, String> {
    read_open_base(&state, &photo_path, |base| {
        let image = base
            .image
            .read_host_fitted(READING_SIZE)
            .map_err(|error| error.to_string())?;
        Ok(film_negative::detect(&image))
    })
    .await
}

/// The inversion that prints the open photo, measured on its uncropped frame.
#[tauri::command]
pub async fn film_negative_auto(
    state: State<'_, AppState>,
    photo_path: String,
    adjustments: DevelopSettings,
) -> Result<FilmNegativeSettings, String> {
    read_open_base(&state, &photo_path, move |base| {
        film_negative::measure(
            &inversion_input(base, &adjustments, READING_SIZE)?,
            &adjustments.film_negative,
        )
        .ok_or_else(|| "this photo does not read as a film negative".to_string())
    })
    .await
}

/// The levels of the open photo and of the photos at `roll`, measured together
/// as one film, by path. A photo of `roll` that is no frame of it is left out.
#[tauri::command]
pub async fn film_negative_roll(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    photo_path: String,
    adjustments: DevelopSettings,
    roll: Vec<String>,
) -> Result<HashMap<String, FilmNegativeSettings>, String> {
    let env = MoodEnv::for_app(&app, &state).await?;
    let develops = env.store.imported_master_develop_for_paths(&roll).await;
    let mut develops = develops.map_err(|error| error.to_string())?;
    // The user waits on it.
    let _quota = governor().acquire(JobKind::Processing).await;
    let open = photo_path.clone();
    read_open_base(&state, &photo_path, move |base| {
        let current = adjustments.film_negative;
        let image = inversion_input(base, &adjustments, READING_SIZE)?;
        let (mut paths, mut frames) = (vec![open], vec![FilmReading::new(&image)]);
        for path in roll {
            // Another photo is open: the answer is dropped.
            if !env.baseline(&paths[0]).1 {
                break;
            }
            match read_closed(&env, &path, develops.remove(&path), current.stock) {
                Ok(None) => {}
                Ok(Some(reading)) => {
                    paths.push(path);
                    frames.push(reading);
                }
                Err(error) => tracing::warn!(path, %error, "photo left out of the film reading"),
            }
        }
        let levels = film_negative::measure_film(&frames, &current)
            .ok_or("these photos do not read as film negatives")?;
        Ok(paths.into_iter().zip(levels).collect())
    })
    .await
}

/// A photo that is not open, read as a frame of `stock`: `None` unless it is
/// inverted as one already, is a scanner file (a TIFF or DNG that carries no
/// exposure) or is recognised as one.
fn read_closed(
    env: &MoodEnv,
    path: &str,
    imported: Option<redlnx_catalog::ImportedDevelop>,
    stock: FilmNegativeStock,
) -> Result<Option<FilmReading>, String> {
    let file = Path::new(path);
    let develop = super::settings_paste::photo_settings(file, imported)?;
    let base = super::mood_jobs::closed_base(env, path, &develop, READING_SIZE)?;
    let image = inversion_input(&base, &develop, READING_SIZE)?;
    let exif = redlnx_core::RawProcessor::new().extract_exif_metadata(file);
    let extension = file.extension().unwrap_or_default().to_ascii_lowercase();
    let scan = ["tif", "tiff", "dng"]
        .iter()
        .any(|known| extension == *known)
        && exif.shutter_speed.unwrap_or(0.0) == 0.0
        && exif.aperture.unwrap_or(0.0) == 0.0;
    let film = develop.film_negative;
    let joins = scan
        || (film.enabled && film.stock == stock)
        || film_negative::detect(&image) == Some(stock);
    Ok(joins.then(|| FilmReading::new(&image)))
}

/// The crop and the straighten that leave the picture inside the film border,
/// `None` when the frame shows no border.
#[tauri::command]
pub async fn film_negative_frame(
    state: State<'_, AppState>,
    photo_path: String,
    adjustments: DevelopSettings,
) -> Result<Option<FilmCrop>, String> {
    read_open_base(&state, &photo_path, move |base| {
        let image = inversion_input(base, &adjustments, READING_SIZE)?;
        Ok(film_negative::frame(&image).and_then(|frame| {
            film_crop(
                &frame,
                (image.width, image.height),
                base.orientation_for(&adjustments.transform).unwrap_or(1),
                &adjustments.transform,
            )
        }))
    })
    .await
}

/// The densities of the open photo's film, for the levels tool.
#[tauri::command]
pub async fn film_negative_scope(
    state: State<'_, AppState>,
    photo_path: String,
    adjustments: DevelopSettings,
) -> Result<FilmNegativeScope, String> {
    read_open_base(&state, &photo_path, move |base| {
        Ok(film_negative::scope(
            &inversion_input(base, &adjustments, READING_SIZE)?,
            &adjustments.film_negative,
        ))
    })
    .await
}
