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

//! What the people index's grouping reads and writes: the events whose
//! photos were recognized since their last grouping, their detections with
//! vectors and assignments, the similarities that calibrate the face
//! threshold, the best faces of the people outside those events, and the
//! new assignments with the people they create.

use sqlx::FromRow;
use uuid::Uuid;

use crate::error::Result;
use crate::faces::AssignmentSource;
use crate::store::{PHOTO_KINDS_SQL, Store};

/// A photo's folder from its primary file's path.
pub(crate) const FOLDER_SQL: &str = r"regexp_replace(f.path, '[/\\][^/\\]*$', '')";

/// Hours between two captures that split a folder into two events.
pub(crate) const EVENT_GAP_HOURS: u32 = 3;

/// `photo_event(asset_id, path, capture_ts, content, event)`: each photo's
/// event is its folder, split where a capture follows the one before it by
/// more than [`EVENT_GAP_HOURS`]; undated photos join their folder's last
/// event. `content` names a photo imported twice once.
pub(crate) fn photo_event_cte() -> String {
    photo_events("")
}

/// [`photo_event_cte`] for the folders the `folders` query selects: an event
/// never leaves its folder, so the rest of the catalog is not read.
pub(crate) fn photo_event_cte_in(folders: &str) -> String {
    photo_events(&format!(" AND {FOLDER_SQL} IN ({folders})"))
}

/// [`photo_event_cte`] for the folder of the photo `asset` names.
pub(crate) fn photo_event_cte_of(asset: &str) -> String {
    photo_event_cte_in(&format!(
        "SELECT {FOLDER_SQL} FROM asset a JOIN file f ON f.id = a.primary_file_id \
         WHERE a.id = {asset}"
    ))
}

fn photo_events(filter: &str) -> String {
    format!(
        "photo_event AS ( \
           SELECT asset_id, path, capture_ts, content, folder || '#' || sum(step) OVER \
                  (PARTITION BY folder ORDER BY capture_ts NULLS LAST, asset_id) AS event \
           FROM (SELECT *, CASE WHEN capture_ts - lag(capture_ts) OVER \
                                  (PARTITION BY folder ORDER BY capture_ts NULLS LAST, asset_id) \
                                > interval '{EVENT_GAP_HOURS} hours' THEN 1 ELSE 0 END AS step \
                 FROM (SELECT a.id AS asset_id, f.path, a.capture_ts, {FOLDER_SQL} AS folder, \
                              coalesce(encode(f.content_fingerprint, 'hex'), a.id::text) AS content \
                       FROM asset a JOIN file f ON f.id = a.primary_file_id \
                       WHERE f.kind IN {PHOTO_KINDS_SQL}{filter}) photo) stepped)"
    )
}

/// A detection's eye distance on the 2048 px long side the grouping's floors
/// are set on; `d` the detection, `fs` its scan.
const EYE_2K_SQL: &str = "d.eye_px * 2048.0 / greatest(fs.frame_w, fs.frame_h)";

/// The floors of a Seed face; `$3`..`$6` in the queries that take them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SeedFloors {
    pub score: f32,
    /// Between the eyes on a 2048 px long side.
    pub eye_px: f32,
    /// Degrees of turn, either side, below which.
    pub yaw: f32,
    pub norm: f32,
}

fn seed_sql() -> String {
    format!(
        "coalesce(d.score >= $3 AND {EYE_2K_SQL} >= $4 AND abs(d.yaw) < $5 AND e.norm >= $6, false)"
    )
}

/// One detection with a vector, as the grouping reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupingFace {
    pub detection_id: Uuid,
    pub asset_id: Uuid,
    pub bbox_norm: Vec<f32>,
    pub score: f32,
    pub yaw: f32,
    /// Between the eyes on a 2048 px long side.
    pub eye_px: f32,
    pub norm: f32,
    pub embedding: Vec<f32>,
    /// Who the face is now, and who said so.
    pub person: Option<(Uuid, AssignmentSource)>,
}

#[derive(FromRow)]
struct GroupingRow {
    detection_id: Uuid,
    asset_id: Uuid,
    bbox_norm: Vec<f32>,
    score: f32,
    yaw: f32,
    eye_px: f32,
    norm: f32,
    embedding: Vec<f32>,
    person_id: Option<Uuid>,
    source: Option<String>,
}

/// A person's best faces in one event: its Seed faces of the highest norm,
/// else its faces of the highest norm, at most five.
#[derive(Debug, Clone, PartialEq)]
pub struct PersonPrototypes {
    pub person_id: Uuid,
    pub event: String,
    pub embeddings: Vec<Vec<f32>>,
}

impl Store {
    /// The events to group again for recognizer `model_id` over
    /// `detector_id`'s scans: those holding a photo whose vectors were
    /// written after its last grouping. Each with its recognized photos, in
    /// capture order.
    pub async fn face_events_to_group(
        &self,
        model_id: &str,
        detector_id: &str,
    ) -> Result<Vec<(String, Vec<Uuid>)>> {
        let rows: Vec<(String, Uuid)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "WITH waiting AS (SELECT s.asset_id FROM ingest_status s \
                 WHERE s.stage = $1 AND s.state = 'done' \
                   AND EXISTS (SELECT 1 FROM face_scan fs \
                               WHERE fs.asset_id = s.asset_id AND fs.detector_id = $3) \
                   AND NOT EXISTS (SELECT 1 FROM ingest_status g \
                     WHERE g.asset_id = s.asset_id AND g.stage = $2 AND g.state = 'done' \
                       AND g.updated_ts >= s.updated_ts)), \
             waiting_folder AS (SELECT DISTINCT {FOLDER_SQL} AS folder FROM waiting w \
                 JOIN asset a ON a.id = w.asset_id JOIN file f ON f.id = a.primary_file_id), \
             {events}, \
             touched AS (SELECT DISTINCT pe.event FROM waiting w \
                 JOIN photo_event pe ON pe.asset_id = w.asset_id) \
             SELECT pe.event, pe.asset_id FROM photo_event pe \
             WHERE pe.event IN (SELECT event FROM touched) \
               AND EXISTS (SELECT 1 FROM ingest_status s WHERE s.asset_id = pe.asset_id \
                           AND s.stage = $1 AND s.state = 'done') \
               AND EXISTS (SELECT 1 FROM face_scan fs \
                           WHERE fs.asset_id = pe.asset_id AND fs.detector_id = $3) \
             ORDER BY pe.event, pe.capture_ts NULLS LAST, pe.asset_id",
            events = photo_event_cte_in("SELECT folder FROM waiting_folder")
        )))
        .bind(crate::faces_embed_stage(model_id))
        .bind(crate::face_queue::faces_group_stage(model_id))
        .bind(detector_id)
        .fetch_all(&self.pool)
        .await?;
        let mut events: Vec<(String, Vec<Uuid>)> = Vec::new();
        for (event, asset_id) in rows {
            match events.last_mut() {
                Some((last, photos)) if *last == event => photos.push(asset_id),
                _ => events.push((event, vec![asset_id])),
            }
        }
        Ok(events)
    }

    /// The photos' `detector_id` detections that carry a `model_id`
    /// vector, with who each is.
    pub async fn face_grouping_faces(
        &self,
        model_id: &str,
        detector_id: &str,
        asset_ids: &[Uuid],
    ) -> Result<Vec<GroupingFace>> {
        let rows = sqlx::query_as::<_, GroupingRow>(sqlx::AssertSqlSafe(format!(
            "SELECT d.id AS detection_id, d.asset_id, d.bbox_norm, d.score, d.yaw, \
                    ({EYE_2K_SQL})::real AS eye_px, e.norm, e.embedding::real[] AS embedding, \
                    a.person_id, a.source \
             FROM face_detection d \
             JOIN face_scan fs ON fs.asset_id = d.asset_id AND fs.detector_id = d.detector_id \
             JOIN face_embedding e ON e.detection_id = d.id AND e.model_id = $1 \
             LEFT JOIN face_assignment a ON a.detection_id = d.id \
             WHERE d.asset_id = ANY($2) AND d.detector_id = $3 \
               AND d.yaw IS NOT NULL AND d.eye_px IS NOT NULL \
             ORDER BY d.asset_id, d.id"
        )))
        .bind(model_id)
        .bind(asset_ids)
        .bind(detector_id)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|row| {
                let person = match (row.person_id, row.source) {
                    (Some(person), Some(source)) => {
                        Some((person, AssignmentSource::from_db(&source)?))
                    }
                    _ => None,
                };
                Ok(GroupingFace {
                    detection_id: row.detection_id,
                    asset_id: row.asset_id,
                    bbox_norm: row.bbox_norm,
                    score: row.score,
                    yaw: row.yaw,
                    eye_px: row.eye_px,
                    norm: row.norm,
                    embedding: row.embedding,
                    person,
                })
            })
            .collect()
    }

    /// The similarities of every two Seed faces of one photo, two people by
    /// construction: they calibrate the face threshold.
    pub async fn face_same_photo_similarities(
        &self,
        model_id: &str,
        detector_id: &str,
        floors: SeedFloors,
    ) -> Result<Vec<f32>> {
        let rows: Vec<(f32,)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "WITH seed AS (SELECT d.id, d.asset_id, e.embedding FROM face_detection d \
                 JOIN face_scan fs ON fs.asset_id = d.asset_id AND fs.detector_id = d.detector_id \
                 JOIN face_embedding e ON e.detection_id = d.id AND e.model_id = $1 \
                 WHERE d.detector_id = $2 AND {seed}) \
             SELECT (1 - (x.embedding <=> y.embedding))::real FROM seed x \
             JOIN seed y ON y.asset_id = x.asset_id AND y.id > x.id",
            seed = seed_sql()
        )))
        .bind(model_id)
        .bind(detector_id)
        .bind(floors.score)
        .bind(floors.eye_px)
        .bind(floors.yaw)
        .bind(floors.norm)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|(similarity,)| similarity).collect())
    }

    /// The face vectors other recognizers than `model_id` left, and their
    /// size on disk.
    pub async fn stale_face_vectors(&self, model_id: &str) -> Result<(i64, i64)> {
        Ok(sqlx::query_as(
            "SELECT count(*), coalesce(sum(pg_column_size(embedding)), 0)::bigint \
             FROM face_embedding WHERE model_id <> $1",
        )
        .bind(model_id)
        .fetch_one(&self.pool)
        .await?)
    }

    /// What other recognizers left: their vectors, their queue and grouping
    /// marks, their vector indexes and their policies, with the policy of the
    /// detection stage that no longer runs on its own. A recognizer change
    /// recognizes every photo again, so none of it would be read again.
    pub async fn drop_other_face_models(&self, model_id: &str) -> Result<()> {
        let embed = crate::face_queue::faces_embed_stage(model_id);
        let group = crate::face_queue::faces_group_stage(model_id);
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM face_embedding WHERE model_id <> $1")
            .bind(model_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "DELETE FROM ingest_status \
             WHERE (stage LIKE 'faces-embed:%' AND stage <> $1) \
                OR (stage LIKE 'faces-group:%' AND stage <> $2)",
        )
        .bind(&embed)
        .bind(&group)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "DELETE FROM job_policy \
             WHERE stage LIKE 'faces-detect:%' OR (stage LIKE 'faces-embed:%' AND stage <> $1)",
        )
        .bind(&embed)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        let keep = format!("face_{}", crate::ingest::hnsw_index_name(model_id));
        let stale: Vec<(String,)> = sqlx::query_as(
            "SELECT indexname FROM pg_indexes \
             WHERE tablename = 'face_embedding' AND indexname LIKE 'face_embedding_hnsw_%' \
               AND indexname <> $1",
        )
        .bind(&keep)
        .fetch_all(&self.pool)
        .await?;
        for (index,) in stale {
            sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
                "DROP INDEX IF EXISTS \"{}\"",
                index.replace('"', "\"\"")
            )))
            .execute(&self.pool)
            .await?;
        }
        Ok(())
    }

    /// The recognizer whose vectors last grouped the people, if any did.
    pub async fn face_grouping_model(&self) -> Result<Option<String>> {
        let row: Option<(String,)> = sqlx::query_as("SELECT model_id FROM face_grouping_model")
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(|(model_id,)| model_id))
    }

    pub async fn set_face_grouping_model(&self, model_id: &str) -> Result<()> {
        sqlx::query(
            "INSERT INTO face_grouping_model (one, model_id) VALUES (true, $1) \
             ON CONFLICT (one) DO UPDATE SET model_id = EXCLUDED.model_id",
        )
        .bind(model_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Every recognized photo waits for its grouping again.
    pub async fn reset_face_grouping(&self, model_id: &str) -> Result<u64> {
        Ok(sqlx::query("DELETE FROM ingest_status WHERE stage = $1")
            .bind(crate::face_queue::faces_group_stage(model_id))
            .execute(&self.pool)
            .await?
            .rows_affected())
    }

    /// The people a grouping from scratch keeps: named, hidden, shown by a
    /// face the user chose, or holding faces the user placed (a merge).
    pub async fn kept_people(&self) -> Result<Vec<Uuid>> {
        let rows: Vec<(Uuid,)> = sqlx::query_as(
            "SELECT p.id FROM person p \
             WHERE p.name IS NOT NULL OR p.hidden OR p.cover_detection_id IS NOT NULL \
                 OR EXISTS (SELECT 1 FROM face_assignment fa \
                     WHERE fa.person_id = p.id AND fa.source <> 'auto')",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|(id,)| id).collect())
    }

    /// Every person's best faces per event, outside the photos `excluded`.
    pub async fn person_prototypes(
        &self,
        model_id: &str,
        detector_id: &str,
        floors: SeedFloors,
        excluded: &[Uuid],
    ) -> Result<Vec<PersonPrototypes>> {
        let rows: Vec<(Uuid, String, Vec<f32>)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "WITH {events}, \
             ranked AS (SELECT a.person_id, pe.event, e.embedding, {seed} AS seed, \
                     bool_or({seed}) OVER (PARTITION BY a.person_id, pe.event) AS any_seed, \
                     row_number() OVER (PARTITION BY a.person_id, pe.event \
                         ORDER BY {seed} DESC, e.norm DESC, d.id) AS place \
                 FROM face_assignment a \
                 JOIN face_detection d ON d.id = a.detection_id \
                 JOIN face_scan fs ON fs.asset_id = d.asset_id AND fs.detector_id = d.detector_id \
                 JOIN face_embedding e ON e.detection_id = d.id AND e.model_id = $1 \
                 JOIN photo_event pe ON pe.asset_id = d.asset_id \
                 WHERE d.detector_id = $2 AND NOT d.asset_id = ANY($7)) \
             SELECT person_id, event, embedding::real[] FROM ranked \
             WHERE place <= 5 AND (seed OR NOT any_seed) \
             ORDER BY person_id, event, place",
            events = photo_event_cte(),
            seed = seed_sql()
        )))
        .bind(model_id)
        .bind(detector_id)
        .bind(floors.score)
        .bind(floors.eye_px)
        .bind(floors.yaw)
        .bind(floors.norm)
        .bind(excluded)
        .fetch_all(&self.pool)
        .await?;
        let mut sets: Vec<PersonPrototypes> = Vec::new();
        for (person_id, event, embedding) in rows {
            match sets.last_mut() {
                Some(set) if set.person_id == person_id && set.event == event => {
                    set.embeddings.push(embedding)
                }
                _ => sets.push(PersonPrototypes {
                    person_id,
                    event,
                    embeddings: vec![embedding],
                }),
            }
        }
        Ok(sets)
    }

    /// Write a grouping of the photos: their auto assignments are replaced by
    /// `assignments` (detection, person), the user's kept; `new_people` are
    /// created first; the photos are marked grouped for `model_id`; people
    /// left without a face, a name or a correction go.
    pub async fn apply_face_grouping(
        &self,
        model_id: &str,
        asset_ids: &[Uuid],
        new_people: &[Uuid],
        assignments: &[(Uuid, Uuid)],
    ) -> Result<()> {
        let (detections, people): (Vec<Uuid>, Vec<Uuid>) = assignments.iter().copied().unzip();
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "DELETE FROM face_assignment a USING face_detection d \
             WHERE d.id = a.detection_id AND a.source = 'auto' AND d.asset_id = ANY($1)",
        )
        .bind(asset_ids)
        .execute(&mut *tx)
        .await?;
        sqlx::query("INSERT INTO person (id) SELECT unnest($1::uuid[])")
            .bind(new_people)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "INSERT INTO face_assignment (detection_id, person_id, source) \
             SELECT detection, person, 'auto' FROM unnest($1::uuid[], $2::uuid[]) AS t(detection, person) \
             ON CONFLICT (detection_id) DO NOTHING",
        )
        .bind(&detections)
        .bind(&people)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO ingest_status (asset_id, stage, state) \
             SELECT id, $2, 'done' FROM unnest($1::uuid[]) AS id \
             ON CONFLICT (asset_id, stage) \
             DO UPDATE SET state = EXCLUDED.state, updated_ts = now()",
        )
        .bind(asset_ids)
        .bind(crate::face_queue::faces_group_stage(model_id))
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "DELETE FROM person p WHERE p.name IS NULL AND NOT p.hidden \
             AND p.cover_detection_id IS NULL \
             AND NOT EXISTS (SELECT 1 FROM face_assignment a WHERE a.person_id = p.id) \
             AND NOT EXISTS (SELECT 1 FROM person_constraint c \
                             WHERE c.person_id = p.id OR c.other_person_id = p.id) \
             AND NOT EXISTS (SELECT 1 FROM merge_history m \
                             WHERE m.into_person = p.id OR m.from_person = p.id)",
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        self.people_changed().await
    }
}
