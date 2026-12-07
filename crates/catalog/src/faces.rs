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

//! The faces of the photos (migration `0060`): each detector's scan of a
//! photo and its detections, each recognizer's vector of a detection, the
//! people, who each detection is, the user's corrections and merges. Dumb
//! persistence: the faces job and the grouping decide, this module moves rows.

use chrono::{DateTime, Utc};
use sqlx::FromRow;
use uuid::Uuid;

use crate::error::{CatalogError, Result};
use crate::store::{Store, parse_vector, vector_literal};

/// A detection to store with its scan, in the coordinates of
/// `face_detection`.
#[derive(Debug, Clone, PartialEq)]
pub struct NewFaceDetection {
    pub bbox_norm: [f32; 4],
    pub landmarks_norm: [f32; 10],
    pub score: f32,
    pub yaw: f32,
    pub eye_px: f32,
}

#[derive(Debug, Clone, PartialEq, FromRow)]
pub struct FaceDetection {
    pub id: Uuid,
    pub asset_id: Uuid,
    pub detector_id: String,
    pub bbox_norm: Vec<f32>,
    /// `None` on a box the user drew, as are `yaw` and `eye_px`.
    pub landmarks_norm: Option<Vec<f32>>,
    pub score: f32,
    pub yaw: Option<f32>,
    pub eye_px: Option<f32>,
    pub is_manual: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FaceScan {
    pub frame_w: i32,
    pub frame_h: i32,
    pub scanned_at: DateTime<Utc>,
    /// The scan's detections and the photo's manual boxes, highest score
    /// first.
    pub detections: Vec<FaceDetection>,
}

/// One recognizer's vector of a detection: unit length, with its length
/// before the normalization.
#[derive(Debug, Clone, PartialEq)]
pub struct FaceVector {
    pub detection_id: Uuid,
    pub embedding: Vec<f32>,
    pub norm: f32,
}

#[derive(Debug, Clone, PartialEq, FromRow)]
pub struct Person {
    pub id: Uuid,
    pub name: Option<String>,
    pub hidden: bool,
    pub created_ts: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AssignmentSource {
    /// Written by the grouping, which rewrites it.
    Auto,
    /// A grouping the user approved.
    UserConfirmed,
    /// A face the user placed.
    UserManual,
}

impl AssignmentSource {
    fn as_db(self) -> &'static str {
        match self {
            AssignmentSource::Auto => "auto",
            AssignmentSource::UserConfirmed => "user_confirmed",
            AssignmentSource::UserManual => "user_manual",
        }
    }

    pub(crate) fn from_db(value: &str) -> Result<Self> {
        match value {
            "auto" => Ok(AssignmentSource::Auto),
            "user_confirmed" => Ok(AssignmentSource::UserConfirmed),
            "user_manual" => Ok(AssignmentSource::UserManual),
            other => Err(CatalogError::Invalid(format!(
                "unknown face assignment source {other}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FaceAssignment {
    pub detection_id: Uuid,
    pub person_id: Uuid,
    pub source: AssignmentSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConstraintKind {
    /// The face in the box is `person_id`.
    Confirm,
    /// The face in the box is not `person_id`.
    Reject,
    /// `person_id` and `other_person_id` stay apart.
    NeverMerge,
    /// The box holds no face.
    NotAFace,
}

impl ConstraintKind {
    fn as_db(self) -> &'static str {
        match self {
            ConstraintKind::Confirm => "confirm",
            ConstraintKind::Reject => "reject",
            ConstraintKind::NeverMerge => "never_merge",
            ConstraintKind::NotAFace => "not_a_face",
        }
    }

    fn from_db(value: &str) -> Result<Self> {
        match value {
            "confirm" => Ok(ConstraintKind::Confirm),
            "reject" => Ok(ConstraintKind::Reject),
            "never_merge" => Ok(ConstraintKind::NeverMerge),
            "not_a_face" => Ok(ConstraintKind::NotAFace),
            other => Err(CatalogError::Invalid(format!(
                "unknown person constraint {other}"
            ))),
        }
    }
}

/// A correction anchored on a photo and a box (`never_merge` on two people);
/// which fields a kind takes is checked by the table.
#[derive(Debug, Clone, PartialEq)]
pub struct PersonConstraint {
    pub kind: ConstraintKind,
    pub person_id: Option<Uuid>,
    pub other_person_id: Option<Uuid>,
    pub asset_id: Option<Uuid>,
    pub bbox_norm: Option<[f32; 4]>,
}

#[derive(Debug, Clone, PartialEq, FromRow)]
pub struct MergeRecord {
    pub id: Uuid,
    pub into_person: Uuid,
    pub from_person: Uuid,
    pub detection_ids: Vec<Uuid>,
    pub ts: DateTime<Utc>,
}

/// IoU at which a correction anchored on a photo and a box finds its
/// detection again after a new scan.
pub const ANCHOR_IOU: f32 = 0.45;

/// Intersection over union of two `[x, y, width, height]` boxes.
pub fn box_iou(a: &[f32], b: &[f32]) -> f32 {
    let (Ok(a), Ok(b)) = (<[f32; 4]>::try_from(a), <[f32; 4]>::try_from(b)) else {
        return 0.0;
    };
    let width = (a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0]);
    let height = (a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1]);
    let inter = width.max(0.0) * height.max(0.0);
    let union = a[2] * a[3] + b[2] * b[3] - inter;
    if union > 0.0 { inter / union } else { 0.0 }
}

const DETECTION_COLUMNS: &str =
    "id, asset_id, detector_id, bbox_norm, landmarks_norm, score, yaw, eye_px, is_manual";

impl Store {
    /// Replace the photo's scan by `detector_id`: its earlier detections go
    /// with their vectors and assignments, the manual boxes stay. Returns the
    /// new detection ids in the order of `detections`.
    pub async fn save_face_scan(
        &self,
        asset_id: Uuid,
        detector_id: &str,
        frame: (i32, i32),
        detections: &[NewFaceDetection],
    ) -> Result<Vec<Uuid>> {
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "DELETE FROM face_detection WHERE asset_id = $1 AND detector_id = $2 AND NOT is_manual",
        )
        .bind(asset_id)
        .bind(detector_id)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO face_scan (asset_id, detector_id, frame_w, frame_h) VALUES ($1, $2, $3, $4) \
             ON CONFLICT (asset_id, detector_id) DO UPDATE \
             SET frame_w = EXCLUDED.frame_w, frame_h = EXCLUDED.frame_h, scanned_at = now()",
        )
        .bind(asset_id)
        .bind(detector_id)
        .bind(frame.0)
        .bind(frame.1)
        .execute(&mut *tx)
        .await?;
        let mut ids = Vec::with_capacity(detections.len());
        for detection in detections {
            let id = Uuid::now_v7();
            sqlx::query(
                "INSERT INTO face_detection \
                 (id, asset_id, detector_id, bbox_norm, landmarks_norm, score, yaw, eye_px) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
            )
            .bind(id)
            .bind(asset_id)
            .bind(detector_id)
            .bind(&detection.bbox_norm[..])
            .bind(&detection.landmarks_norm[..])
            .bind(detection.score)
            .bind(detection.yaw)
            .bind(detection.eye_px)
            .execute(&mut *tx)
            .await?;
            ids.push(id);
        }
        tx.commit().await?;
        Ok(ids)
    }

    /// The photo's scan by `detector_id`; `None` when that detector has not
    /// seen it.
    pub async fn face_scan(&self, asset_id: Uuid, detector_id: &str) -> Result<Option<FaceScan>> {
        let scan: Option<(i32, i32, DateTime<Utc>)> = sqlx::query_as(
            "SELECT frame_w, frame_h, scanned_at FROM face_scan \
             WHERE asset_id = $1 AND detector_id = $2",
        )
        .bind(asset_id)
        .bind(detector_id)
        .fetch_optional(&self.pool)
        .await?;
        let Some((frame_w, frame_h, scanned_at)) = scan else {
            return Ok(None);
        };
        let detections = sqlx::query_as::<_, FaceDetection>(sqlx::AssertSqlSafe(format!(
            "SELECT {DETECTION_COLUMNS} FROM face_detection \
             WHERE asset_id = $1 AND (detector_id = $2 OR is_manual) ORDER BY score DESC, id"
        )))
        .bind(asset_id)
        .bind(detector_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(Some(FaceScan {
            frame_w,
            frame_h,
            scanned_at,
            detections,
        }))
    }

    /// Store each detection's vector from `model_id`, replacing an earlier
    /// one.
    pub async fn save_face_embeddings(&self, model_id: &str, vectors: &[FaceVector]) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        for vector in vectors {
            sqlx::query(
                "INSERT INTO face_embedding (detection_id, model_id, embedding, norm) \
                 VALUES ($1, $2, $3::halfvec, $4) \
                 ON CONFLICT (detection_id, model_id) \
                 DO UPDATE SET embedding = EXCLUDED.embedding, norm = EXCLUDED.norm",
            )
            .bind(vector.detection_id)
            .bind(model_id)
            .bind(vector_literal(&vector.embedding))
            .bind(vector.norm)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// The `model_id` vectors of the photos' detections.
    pub async fn face_embeddings(
        &self,
        model_id: &str,
        asset_ids: &[Uuid],
    ) -> Result<Vec<FaceVector>> {
        let rows: Vec<(Uuid, String, f32)> = sqlx::query_as(
            "SELECT e.detection_id, e.embedding::text, e.norm FROM face_embedding e \
             JOIN face_detection d ON d.id = e.detection_id \
             WHERE e.model_id = $1 AND d.asset_id = ANY($2) ORDER BY e.detection_id",
        )
        .bind(model_id)
        .bind(asset_ids)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|(detection_id, embedding, norm)| {
                Ok(FaceVector {
                    detection_id,
                    embedding: parse_vector(&embedding)?,
                    norm,
                })
            })
            .collect()
    }

    pub async fn create_person(&self, name: Option<&str>) -> Result<Uuid> {
        let id = Uuid::now_v7();
        sqlx::query("INSERT INTO person (id, name) VALUES ($1, $2)")
            .bind(id)
            .bind(name)
            .execute(&self.pool)
            .await?;
        Ok(id)
    }

    pub async fn rename_person(&self, person_id: Uuid, name: Option<&str>) -> Result<()> {
        let updated = sqlx::query("UPDATE person SET name = $2 WHERE id = $1")
            .bind(person_id)
            .bind(name)
            .execute(&self.pool)
            .await?;
        person_found(updated.rows_affected(), person_id)
    }

    pub async fn set_person_hidden(&self, person_id: Uuid, hidden: bool) -> Result<()> {
        let updated = sqlx::query("UPDATE person SET hidden = $2 WHERE id = $1")
            .bind(person_id)
            .bind(hidden)
            .execute(&self.pool)
            .await?;
        person_found(updated.rows_affected(), person_id)
    }

    /// Forget a person: the vectors of its faces, its name, assignments,
    /// constraints and merges go. Its faces stay as detections and are not
    /// grouped again until recognized again.
    pub async fn forget_person(&self, person_id: Uuid) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "DELETE FROM face_embedding e USING face_assignment a \
             WHERE a.detection_id = e.detection_id AND a.person_id = $1",
        )
        .bind(person_id)
        .execute(&mut *tx)
        .await?;
        let deleted = sqlx::query("DELETE FROM person WHERE id = $1")
            .bind(person_id)
            .execute(&mut *tx)
            .await?;
        person_found(deleted.rows_affected(), person_id)?;
        tx.commit().await?;
        self.people_changed().await?;
        Ok(())
    }

    pub async fn persons(&self) -> Result<Vec<Person>> {
        Ok(sqlx::query_as::<_, Person>(
            "SELECT id, name, hidden, created_ts FROM person ORDER BY created_ts, id",
        )
        .fetch_all(&self.pool)
        .await?)
    }

    /// Assign the detections to `person_id`. An auto assignment leaves the
    /// user's rows alone; a user's one also records a confirm constraint on
    /// the detection's photo and box, in place of an earlier one on the same
    /// box, so it outlives a new scan and a new recognizer.
    pub async fn assign_faces(
        &self,
        person_id: Uuid,
        detection_ids: &[Uuid],
        source: AssignmentSource,
    ) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        let only_auto = if source == AssignmentSource::Auto {
            " WHERE face_assignment.source = 'auto'"
        } else {
            ""
        };
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO face_assignment (detection_id, person_id, source) \
             SELECT id, $2, $3 FROM face_detection WHERE id = ANY($1) \
             ON CONFLICT (detection_id) DO UPDATE \
             SET person_id = EXCLUDED.person_id, source = EXCLUDED.source{only_auto}"
        )))
        .bind(detection_ids)
        .bind(person_id)
        .bind(source.as_db())
        .execute(&mut *tx)
        .await?;
        if source != AssignmentSource::Auto {
            sqlx::query(
                "DELETE FROM person_constraint c USING face_detection d \
                 WHERE d.id = ANY($1) AND c.kind = 'confirm' \
                 AND c.asset_id = d.asset_id AND c.bbox_norm = d.bbox_norm",
            )
            .bind(detection_ids)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "INSERT INTO person_constraint (id, kind, person_id, asset_id, bbox_norm) \
                 SELECT gen_random_uuid(), 'confirm', $2, asset_id, bbox_norm \
                 FROM face_detection WHERE id = ANY($1)",
            )
            .bind(detection_ids)
            .bind(person_id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        self.people_changed().await?;
        Ok(())
    }

    /// Who the photos' detections are.
    pub async fn face_assignments(&self, asset_ids: &[Uuid]) -> Result<Vec<FaceAssignment>> {
        let rows: Vec<(Uuid, Uuid, String)> = sqlx::query_as(
            "SELECT a.detection_id, a.person_id, a.source FROM face_assignment a \
             JOIN face_detection d ON d.id = a.detection_id \
             WHERE d.asset_id = ANY($1) ORDER BY a.detection_id",
        )
        .bind(asset_ids)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|(detection_id, person_id, source)| {
                Ok(FaceAssignment {
                    detection_id,
                    person_id,
                    source: AssignmentSource::from_db(&source)?,
                })
            })
            .collect()
    }

    pub async fn add_person_constraint(&self, constraint: &PersonConstraint) -> Result<Uuid> {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO person_constraint \
             (id, kind, person_id, other_person_id, asset_id, bbox_norm) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(id)
        .bind(constraint.kind.as_db())
        .bind(constraint.person_id)
        .bind(constraint.other_person_id)
        .bind(constraint.asset_id)
        .bind(constraint.bbox_norm.as_ref().map(|bbox| &bbox[..]))
        .execute(&self.pool)
        .await?;
        Ok(id)
    }

    /// Every constraint with its id, oldest first.
    pub async fn person_constraints(&self) -> Result<Vec<(Uuid, PersonConstraint)>> {
        type Row = (
            Uuid,
            String,
            Option<Uuid>,
            Option<Uuid>,
            Option<Uuid>,
            Option<Vec<f32>>,
        );
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT id, kind, person_id, other_person_id, asset_id, bbox_norm \
             FROM person_constraint ORDER BY created_ts, id",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|(id, kind, person_id, other_person_id, asset_id, bbox)| {
                let bbox_norm = bbox
                    .map(|bbox| {
                        <[f32; 4]>::try_from(bbox.as_slice()).map_err(|_| {
                            CatalogError::Invalid(format!("person constraint {id} box"))
                        })
                    })
                    .transpose()?;
                Ok((
                    id,
                    PersonConstraint {
                        kind: ConstraintKind::from_db(&kind)?,
                        person_id,
                        other_person_id,
                        asset_id,
                        bbox_norm,
                    },
                ))
            })
            .collect()
    }

    pub async fn delete_person_constraint(&self, constraint_id: Uuid) -> Result<()> {
        sqlx::query("DELETE FROM person_constraint WHERE id = $1")
            .bind(constraint_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// The merges into `person_id`, the latest first.
    pub async fn merges_into(&self, person_id: Uuid) -> Result<Vec<MergeRecord>> {
        Ok(sqlx::query_as::<_, MergeRecord>(
            "SELECT id, into_person, from_person, detection_ids, ts FROM merge_history \
             WHERE into_person = $1 ORDER BY ts DESC, id DESC",
        )
        .bind(person_id)
        .fetch_all(&self.pool)
        .await?)
    }
}

fn person_found(rows: u64, person_id: Uuid) -> Result<()> {
    if rows == 0 {
        return Err(CatalogError::Invalid(format!("no person {person_id}")));
    }
    Ok(())
}
