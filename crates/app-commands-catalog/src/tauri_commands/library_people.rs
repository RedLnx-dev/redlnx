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

//! Commands of the people the faces index groups: who is in a scope (the
//! catalog, folders, collections, a span of dates, one photo's event) and
//! their photos, a photo's faces and who a face is, and the user's
//! corrections. Thin: the queries and corrections live in the catalog store,
//! the grouping that reads them in `redlnx_app::face_grouping`.

use redlnx_app::command_support::face_index_models;
use redlnx_catalog::{
    AssignmentSource, FacePerson, FaceRef, FacesScope, PeopleScope, PersonSummary, PhotoFace, Store,
};
use uuid::Uuid;

async fn store() -> Result<Store, String> {
    Ok(Store::new(super::library::library_pool().await?))
}

/// A model's id, hashing its file the first time: blocking work.
async fn model_id(model: fn() -> Result<String, String>) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(model)
        .await
        .map_err(|error| format!("faces models: {error}"))?
}

fn no_pass_running() -> Result<(), String> {
    if super::library_faces::is_pass_held() {
        return Err("a faces pass is running".to_string());
    }
    Ok(())
}

/// The people with a face in the scope (none: the whole catalog).
#[tauri::command]
pub async fn library_people_list(scope: Option<PeopleScope>) -> Result<Vec<PersonSummary>, String> {
    let model = model_id(face_index_models::recognizer_id).await?;
    let scope = scope.unwrap_or_default();
    let store = store().await?;
    // The crops made are read only by a list that counts: the whole catalog's
    // reads the count kept while it stands.
    let counted = scope.is_catalog()
        && store
            .catalog_people_counted(&model)
            .await
            .map_err(|error| error.to_string())?;
    let cut = if counted {
        Vec::new()
    } else {
        tauri::async_runtime::spawn_blocking(redlnx_app::command_support::library::cut_face_crops)
            .await
            .map_err(|error| format!("face crops: {error}"))?
    };
    store
        .people_in_scope(&scope, &model, &cut)
        .await
        .map_err(|error| error.to_string())
}

/// The person's photos in the scope (none: the whole catalog), by capture.
#[tauri::command]
pub async fn library_people_photos(
    person_id: Uuid,
    scope: Option<PeopleScope>,
) -> Result<Vec<Uuid>, String> {
    store()
        .await?
        .person_photos(person_id, &scope.unwrap_or_default())
        .await
        .map_err(|error| error.to_string())
}

/// The person's faces in the scope (none: the whole catalog), by capture.
#[tauri::command]
pub async fn library_people_faces(
    person_id: Uuid,
    scope: Option<PeopleScope>,
) -> Result<Vec<FaceRef>, String> {
    store()
        .await?
        .person_faces(person_id, &scope.unwrap_or_default())
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn library_people_of_face(detection_id: Uuid) -> Result<Option<FacePerson>, String> {
    store()
        .await?
        .detection_person(detection_id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn library_people_photo_faces(asset_id: Uuid) -> Result<Vec<PhotoFace>, String> {
    let detector = model_id(face_index_models::detector_id).await?;
    store()
        .await?
        .photo_faces(asset_id, &detector)
        .await
        .map_err(|error| error.to_string())
}

/// The face as a small square WebP, for the people's tiles.
#[tauri::command]
pub async fn library_people_face_crop(detection_id: Uuid) -> Result<tauri::ipc::Response, String> {
    redlnx_app::command_support::library::library_face_crop_bytes(detection_id, false)
        .await
        .map(tauri::ipc::Response::new)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct SimilarPerson {
    pub person_id: Uuid,
    pub similarity: f32,
}

/// The people most like this one, the candidates of a merge.
#[tauri::command]
pub async fn library_people_similar(
    person_id: Uuid,
    limit: Option<i64>,
) -> Result<Vec<SimilarPerson>, String> {
    let model = model_id(face_index_models::recognizer_id).await?;
    let rows = store()
        .await?
        .similar_people(person_id, &model, limit.unwrap_or(12).clamp(1, 60))
        .await
        .map_err(|error| error.to_string())?;
    Ok(rows
        .into_iter()
        .map(|(person_id, similarity)| SimilarPerson {
            person_id,
            similarity,
        })
        .collect())
}

/// "This is that person" for each face.
#[tauri::command]
pub async fn library_people_assign_faces(
    detection_ids: Vec<Uuid>,
    person_id: Uuid,
) -> Result<(), String> {
    let _held = redlnx_app::face_grouping::grouping_lock().lock().await;
    store()
        .await?
        .assign_faces(person_id, &detection_ids, AssignmentSource::UserManual)
        .await
        .map_err(|error| error.to_string())
}

/// Show the person by this face; none goes back to the best face.
#[tauri::command]
pub async fn library_people_set_cover(
    person_id: Uuid,
    detection_id: Option<Uuid>,
) -> Result<(), String> {
    store()
        .await?
        .set_person_cover(person_id, detection_id)
        .await
        .map_err(|error| error.to_string())?;
    // The one face chosen by hand is cut sharp, from the photo where nothing
    // stored is: a single read, asked for.
    if let Some(detection_id) = detection_id
        && let Err(error) =
            redlnx_app::command_support::library::library_face_crop_bytes(detection_id, true).await
    {
        tracing::warn!(%error, "cover crop");
    }
    Ok(())
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct EventSpan {
    pub folder: String,
    pub from: Option<chrono::DateTime<chrono::Utc>>,
    pub to: Option<chrono::DateTime<chrono::Utc>>,
}

/// The event that holds the photo, as a folder and a span of captures the
/// photo filters already read.
#[tauri::command]
pub async fn library_people_event_span(asset_id: Uuid) -> Result<Option<EventSpan>, String> {
    Ok(store()
        .await?
        .event_span(asset_id)
        .await
        .map_err(|error| error.to_string())?
        .map(|(folder, from, to)| EventSpan { folder, from, to }))
}

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct StaleFaceVectors {
    pub vectors: i64,
    pub bytes: i64,
}

async fn stale_face_vectors(model: &str) -> Result<StaleFaceVectors, String> {
    let (vectors, bytes) = store()
        .await?
        .stale_face_vectors(model)
        .await
        .map_err(|error| error.to_string())?;
    Ok(StaleFaceVectors { vectors, bytes })
}

/// The face vectors a recognizer other than the installed one left: a model
/// change recognizes every photo again and never reads them. None while the
/// chosen recognizer's file is missing: the installed one is then a stand-in.
#[tauri::command]
pub async fn library_faces_stale() -> Result<StaleFaceVectors, String> {
    if super::library_faces::recognizer_fell_back().await? {
        return Ok(StaleFaceVectors::default());
    }
    let model = model_id(face_index_models::recognizer_id).await?;
    stale_face_vectors(&model).await
}

/// Remove them, with their queues, indexes and policies.
#[tauri::command]
pub async fn library_faces_drop_stale() -> Result<StaleFaceVectors, String> {
    no_pass_running()?;
    if super::library_faces::recognizer_fell_back().await? {
        return Ok(StaleFaceVectors::default());
    }
    let _held = redlnx_app::face_grouping::grouping_lock().lock().await;
    let model = model_id(face_index_models::recognizer_id).await?;
    store()
        .await?
        .drop_other_face_models(&model)
        .await
        .map_err(|error| error.to_string())?;
    stale_face_vectors(&model).await
}

/// Group every recognized photo again, as one pass over the whole catalog.
#[tauri::command]
pub async fn library_people_regroup() -> Result<(), String> {
    super::library_faces::regroup().await
}

/// Where the grouping that runs now stands; none when none runs.
#[tauri::command]
pub fn library_people_grouping_progress() -> Option<redlnx_app::face_grouping::GroupingProgress> {
    redlnx_app::face_grouping::grouping_progress()
}

/// Name a person; an empty name takes the name away.
#[tauri::command]
pub async fn library_people_rename(person_id: Uuid, name: Option<String>) -> Result<(), String> {
    let _held = redlnx_app::face_grouping::grouping_lock().lock().await;
    let name = name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty());
    store()
        .await?
        .rename_person(person_id, name)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn library_people_hide(person_id: Uuid, hidden: bool) -> Result<(), String> {
    let _held = redlnx_app::face_grouping::grouping_lock().lock().await;
    store()
        .await?
        .set_person_hidden(person_id, hidden)
        .await
        .map_err(|error| error.to_string())
}

/// Merge `from` into `into`; the merge's id undoes it.
#[tauri::command]
pub async fn library_people_merge(into: Uuid, from: Uuid) -> Result<Uuid, String> {
    let _held = redlnx_app::face_grouping::grouping_lock().lock().await;
    store()
        .await?
        .merge_people(into, from)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn library_people_undo_merge(merge_id: Uuid) -> Result<(), String> {
    let _held = redlnx_app::face_grouping::grouping_lock().lock().await;
    store()
        .await?
        .undo_people_merge(merge_id)
        .await
        .map_err(|error| error.to_string())
}

/// "Not this person" for each face.
#[tauri::command]
pub async fn library_people_reject_faces(detection_ids: Vec<Uuid>) -> Result<(), String> {
    let _held = redlnx_app::face_grouping::grouping_lock().lock().await;
    store()
        .await?
        .reject_faces(&detection_ids)
        .await
        .map_err(|error| error.to_string())
}

/// "Two different people".
#[tauri::command]
pub async fn library_people_keep_apart(
    person_id: Uuid,
    other_person_id: Uuid,
) -> Result<(), String> {
    let _held = redlnx_app::face_grouping::grouping_lock().lock().await;
    store()
        .await?
        .keep_people_apart(person_id, other_person_id)
        .await
        .map_err(|error| error.to_string())
}

/// "Not a face" for each box.
#[tauri::command]
pub async fn library_people_not_faces(detection_ids: Vec<Uuid>) -> Result<(), String> {
    let _held = redlnx_app::face_grouping::grouping_lock().lock().await;
    store()
        .await?
        .mark_not_faces(&detection_ids)
        .await
        .map_err(|error| error.to_string())
}

/// Forget a person and the vectors of its faces.
#[tauri::command]
pub async fn library_people_forget(person_id: Uuid) -> Result<(), String> {
    let _held = redlnx_app::face_grouping::grouping_lock().lock().await;
    no_pass_running()?;
    store()
        .await?
        .forget_person(person_id)
        .await
        .map_err(|error| error.to_string())
}

/// Erase the face vectors of the photos under the folders and in the
/// collections, keeping people and names; recognition reads them again.
#[tauri::command]
pub async fn library_people_erase_vectors(
    folders: Option<Vec<String>>,
    collections: Option<Vec<Uuid>>,
) -> Result<u64, String> {
    let scope = FacesScope {
        folders: folders.unwrap_or_default(),
        collections: collections.unwrap_or_default(),
    };
    if scope == FacesScope::default() {
        return Err("no folder or collection to erase the face vectors of".to_string());
    }
    erase(scope).await
}

/// Erase every face vector, keeping people and names.
#[tauri::command]
pub async fn library_people_erase_all_vectors() -> Result<u64, String> {
    erase(FacesScope::default()).await
}

async fn erase(scope: FacesScope) -> Result<u64, String> {
    no_pass_running()?;
    let _held = redlnx_app::face_grouping::grouping_lock().lock().await;
    store()
        .await?
        .delete_face_vectors(&scope)
        .await
        .map_err(|error| error.to_string())
}
