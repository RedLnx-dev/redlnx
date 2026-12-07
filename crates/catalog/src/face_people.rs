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

//! The people as the user sees and corrects them: who is in a scope (the
//! catalog, folders, collections, a span of dates, one photo's event), a
//! person's photos, the faces of a photo, and the corrections: merge and its
//! undo, "not this person", "two different people", "not a face", forget a
//! person, erase the vectors of a scope.

use chrono::{DateTime, Utc};
use sqlx::FromRow;
use uuid::Uuid;

use crate::error::{CatalogError, Result};
use crate::face_grouping::{photo_event_cte, photo_event_cte_of};
use crate::face_queue::{FACES_STAGE_PREFIX, FacesScope, scope_folders, scope_sql};
use crate::faces::{ANCHOR_IOU, AssignmentSource, box_iou};
use crate::ingest::{face_vector, model_literal};
use crate::store::{PHOTO_KINDS_SQL, Store};

/// The photos a people query reads: those of `photos` (none named: every
/// photo), taken from `from` and before `to`, in the event of
/// `event_of`. A filter over the catalog, never a copy.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PeopleScope {
    #[serde(default, flatten)]
    pub photos: FacesScope,
    #[serde(default)]
    pub from: Option<DateTime<Utc>>,
    #[serde(default)]
    pub to: Option<DateTime<Utc>>,
    /// The event (folder and span of captures) that holds this photo.
    #[serde(default)]
    pub event_of: Option<Uuid>,
}

impl PeopleScope {
    pub fn is_catalog(&self) -> bool {
        *self == Self::default()
    }
}

/// A face that shows a person: its photo and its box, normalized to the
/// oriented photo before its crop.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct FaceRef {
    pub detection_id: Uuid,
    pub asset_id: Uuid,
    pub bbox_norm: Vec<f32>,
}

/// A person in a scope.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct PersonSummary {
    pub id: Uuid,
    pub name: Option<String>,
    pub hidden: bool,
    /// Photos in the scope, a photo imported twice once.
    pub photos: i64,
    pub events: i64,
    /// The scope's face that shows the person best.
    pub cover: FaceRef,
}

/// A face of a photo and who it is.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct PhotoFace {
    pub detection_id: Uuid,
    pub bbox_norm: Vec<f32>,
    pub score: f32,
    pub is_manual: bool,
    pub person: Option<FacePerson>,
}

/// Who a face is, and who said so.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct FacePerson {
    pub person_id: Uuid,
    pub name: Option<String>,
    pub source: AssignmentSource,
    pub hidden: bool,
}

/// What [`Store::face_crop_source`] reads of a face.
#[derive(Debug, Clone, FromRow)]
pub struct FaceCropSource {
    pub asset_id: Uuid,
    pub bbox_norm: Vec<f32>,
    pub developed: bool,
    pub path: Option<String>,
    pub keeps: bool,
}

#[derive(FromRow)]
struct SummaryRow {
    id: Uuid,
    name: Option<String>,
    hidden: bool,
    photos: i64,
    events: i64,
    detection_id: Uuid,
    asset_id: Uuid,
    bbox_norm: Vec<f32>,
}

#[derive(FromRow)]
struct PhotoFaceRow {
    detection_id: Uuid,
    bbox_norm: Vec<f32>,
    score: f32,
    is_manual: bool,
    person_id: Option<Uuid>,
    name: Option<String>,
    source: Option<String>,
    hidden: Option<bool>,
}

fn face_person(
    person_id: Option<Uuid>,
    name: Option<String>,
    source: Option<String>,
    hidden: bool,
) -> Result<Option<FacePerson>> {
    match (person_id, source) {
        (Some(person_id), Some(source)) => Ok(Some(FacePerson {
            person_id,
            name,
            source: AssignmentSource::from_db(&source)?,
            hidden,
        })),
        _ => Ok(None),
    }
}

/// `WITH photo_event, scoped`: the scope's photos with their events. `$1`
/// the folders, `$2` the collections, `$3` from, `$4` to, `$5` the photo
/// whose event.
fn scoped_sql() -> String {
    format!(
        "WITH {events}, \
         scoped AS (SELECT pe.* FROM photo_event pe \
             JOIN asset a ON a.id = pe.asset_id JOIN file f ON f.id = a.primary_file_id \
             WHERE {scope} \
               AND ($3::timestamptz IS NULL OR pe.capture_ts >= $3) \
               AND ($4::timestamptz IS NULL OR pe.capture_ts < $4) \
               AND ($5::uuid IS NULL \
                    OR pe.event = (SELECT event FROM photo_event WHERE asset_id = $5)))",
        events = photo_event_cte(),
        scope = scope_sql(1)
    )
}

fn bind_scope<'q, O>(
    query: sqlx::query::QueryAs<'q, sqlx::Postgres, O, sqlx::postgres::PgArguments>,
    scope: &'q PeopleScope,
) -> sqlx::query::QueryAs<'q, sqlx::Postgres, O, sqlx::postgres::PgArguments> {
    query
        .bind(scope_folders(&scope.photos))
        .bind(&scope.photos.collections)
        .bind(scope.from)
        .bind(scope.to)
        .bind(scope.event_of)
}

/// The people of the scope counted: `faces` (each face of a person with its
/// photo, event and tier), `cover` (the face that shows each) and `counts`.
/// `$6` is the recognizer, `$7` the faces whose crop is made.
fn people_counted_sql() -> String {
    format!(
        "{scoped}, \
         faces AS (SELECT fa.person_id, d.id AS detection_id, d.asset_id, d.bbox_norm, \
                 s.content, s.event, e.norm, \
                 CASE WHEN d.eye_px * 2048.0 / greatest(fs.frame_w, fs.frame_h) >= 40 \
                           AND abs(d.yaw) < 25 AND d.score >= 0.7 THEN 0 \
                      WHEN d.eye_px * 2048.0 / greatest(fs.frame_w, fs.frame_h) >= 22 \
                           AND abs(d.yaw) < 35 THEN 1 \
                      ELSE 2 END AS tier \
             FROM face_assignment fa \
             JOIN face_detection d ON d.id = fa.detection_id \
             JOIN scoped s ON s.asset_id = d.asset_id \
             LEFT JOIN face_scan fs ON fs.asset_id = d.asset_id AND fs.detector_id = d.detector_id \
             LEFT JOIN face_embedding e ON e.detection_id = d.id AND e.model_id = $6), \
         cover AS (SELECT DISTINCT ON (f.person_id) f.person_id, f.detection_id, f.asset_id, \
                 f.bbox_norm \
             FROM faces f JOIN person cp ON cp.id = f.person_id \
             ORDER BY f.person_id, f.detection_id = cp.cover_detection_id DESC NULLS LAST, \
                 f.detection_id IN (SELECT unnest($7::uuid[])) DESC, \
                 f.tier, f.bbox_norm[3] * f.bbox_norm[4] DESC, f.norm DESC NULLS LAST, \
                 f.detection_id), \
         counts AS (SELECT person_id, count(DISTINCT content) AS photos, \
                 count(DISTINCT event) AS events FROM faces GROUP BY person_id)",
        scoped = scoped_sql()
    )
}

const PEOPLE_COUNT_STANDS: &str =
    "SELECT coalesce(status = 'fresh' AND model_id = $1, false) FROM person_summary_state";

/// People in the catalog above which the crops of strangers' faces are not
/// kept on disk: past it most of the people are met once, in the background.
const STRANGERS_ABOVE_PEOPLE: i64 = 20_000;

/// The people `people_counted_sql` counted, with their cover.
const PEOPLE_COUNTED: &str =
    "FROM person p JOIN counts n ON n.person_id = p.id JOIN cover c ON c.person_id = p.id";

impl Store {
    /// The people with a face in `scope`, each with its photos and events
    /// there and the face that shows it best: frontal (under 25 degrees),
    /// 40 px or more between the eyes on a 2048 px side and a score of 0.7,
    /// else under 35 degrees and 22 px, then the one that fills most of its
    /// photo (the stored previews show it best), then the longest `model_id`
    /// vector.
    /// A face of `cut`, those whose crop is already made, goes before the
    /// others: a regrouping does not send the list back to the photos.
    /// The whole catalog lists by events, then photos, from the count kept in
    /// `person_summary`; a narrower scope by photos, counted as asked.
    pub async fn people_in_scope(
        &self,
        scope: &PeopleScope,
        model_id: &str,
        cut: &[Uuid],
    ) -> Result<Vec<PersonSummary>> {
        let rows = if scope.is_catalog() {
            self.count_catalog_people(model_id, cut).await?;
            sqlx::query_as::<_, SummaryRow>(
                "SELECT p.id, p.name, p.hidden, s.photos, s.events, s.detection_id, s.asset_id, \
                        s.bbox_norm \
                 FROM person_summary s JOIN person p ON p.id = s.person_id \
                 ORDER BY s.events DESC, s.photos DESC, p.id",
            )
            .fetch_all(&self.pool)
            .await?
        } else {
            let sql = format!(
                "{counted} SELECT p.id, p.name, p.hidden, n.photos, n.events, c.detection_id, \
                        c.asset_id, c.bbox_norm \
                 {PEOPLE_COUNTED} ORDER BY n.photos DESC, n.events DESC, p.id",
                counted = people_counted_sql()
            );
            bind_scope(
                sqlx::query_as::<_, SummaryRow>(sqlx::AssertSqlSafe(sql)),
                scope,
            )
            .bind(model_id)
            .bind(cut)
            .fetch_all(&self.pool)
            .await?
        };
        Ok(rows
            .into_iter()
            .map(|row| PersonSummary {
                id: row.id,
                name: row.name,
                hidden: row.hidden,
                photos: row.photos,
                events: row.events,
                cover: FaceRef {
                    detection_id: row.detection_id,
                    asset_id: row.asset_id,
                    bbox_norm: row.bbox_norm,
                },
            })
            .collect())
    }

    /// Whether the count of the catalog's people kept in `person_summary`
    /// stands: nothing it reads changed since (the table's triggers) and it is
    /// `model_id`'s.
    pub async fn catalog_people_counted(&self, model_id: &str) -> Result<bool> {
        Ok(sqlx::query_scalar(PEOPLE_COUNT_STANDS)
            .bind(model_id)
            .fetch_one(&self.pool)
            .await?)
    }

    /// Said once a change of who is who is committed: a count of the people
    /// that began while it ran read them as they were, and is not to be
    /// called fresh.
    pub(crate) async fn people_changed(&self) -> Result<()> {
        sqlx::query("UPDATE person_summary_state SET status = 'stale' WHERE status <> 'stale'")
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Count the whole catalog's people into `person_summary` unless the count
    /// kept there stands. `cut` are the faces whose crop is made, read only
    /// when it counts.
    pub async fn count_catalog_people(&self, model_id: &str, cut: &[Uuid]) -> Result<()> {
        if self.catalog_people_counted(model_id).await? {
            return Ok(());
        }
        let mut tx = self.pool.begin().await?;
        // One count at a time; the list that waited reads the other's.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext('person_summary'))")
            .execute(&mut *tx)
            .await?;
        if sqlx::query_scalar(PEOPLE_COUNT_STANDS)
            .bind(model_id)
            .fetch_one(&mut *tx)
            .await?
        {
            tx.commit().await?;
            return Ok(());
        }
        // Committed before the count reads anything: a change made while it
        // runs turns the state stale again, and the count is not called fresh.
        sqlx::query("UPDATE person_summary_state SET status = 'counting', model_id = $1")
            .bind(model_id)
            .execute(&self.pool)
            .await?;
        sqlx::query("DELETE FROM person_summary")
            .execute(&mut *tx)
            .await?;
        let scope = PeopleScope::default();
        let sql = format!(
            "{counted} INSERT INTO person_summary \
                 (person_id, photos, events, detection_id, asset_id, bbox_norm) \
             SELECT p.id, n.photos, n.events, c.detection_id, c.asset_id, c.bbox_norm \
             {PEOPLE_COUNTED}",
            counted = people_counted_sql()
        );
        // `bind_scope` binds a query of rows; the insert returns none.
        bind_scope(
            sqlx::query_as::<_, (i32,)>(sqlx::AssertSqlSafe(sql)),
            &scope,
        )
        .bind(model_id)
        .bind(cut)
        .fetch_optional(&mut *tx)
        .await?;
        sqlx::query("UPDATE person_summary_state SET status = 'fresh' WHERE status = 'counting'")
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// The person's photos in `scope`, in capture order.
    pub async fn person_photos(&self, person_id: Uuid, scope: &PeopleScope) -> Result<Vec<Uuid>> {
        let sql = format!(
            "{scoped} \
             SELECT s.asset_id FROM scoped s \
             WHERE EXISTS (SELECT 1 FROM face_assignment fa \
                 JOIN face_detection d ON d.id = fa.detection_id \
                 WHERE fa.person_id = $6 AND d.asset_id = s.asset_id) \
             ORDER BY s.capture_ts NULLS LAST, s.asset_id",
            scoped = scoped_sql()
        );
        let rows: Vec<(Uuid,)> = bind_scope(sqlx::query_as(sqlx::AssertSqlSafe(sql)), scope)
            .bind(person_id)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(|(asset_id,)| asset_id).collect())
    }

    /// The people whose faces lie nearest this person's best faces, most
    /// alike first, without those the user kept apart from it: the
    /// candidates of a merge. The person's five longest vectors (the
    /// recognizer's own measure of quality) each find their nearest faces
    /// of other people through the model's HNSW index; the likeness of a
    /// person is its closest face.
    pub async fn similar_people(
        &self,
        person_id: Uuid,
        model_id: &str,
        limit: i64,
    ) -> Result<Vec<(Uuid, f32)>> {
        let Some(dims) = self.face_vector_dims(model_id).await? else {
            return Ok(Vec::new());
        };
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET LOCAL hnsw.ef_search = 200")
            .execute(&mut *tx)
            .await?;
        // The nearest faces are mostly the person's own: the scan goes on past
        // them. An older pgvector without the setting must not abort.
        sqlx::query("SAVEPOINT hnsw_iterative")
            .execute(&mut *tx)
            .await?;
        if sqlx::query("SET LOCAL hnsw.iterative_scan = 'relaxed_order'")
            .execute(&mut *tx)
            .await
            .is_err()
        {
            sqlx::query("ROLLBACK TO SAVEPOINT hnsw_iterative")
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query("RELEASE SAVEPOINT hnsw_iterative")
            .execute(&mut *tx)
            .await?;
        let vector = face_vector("e.", dims);
        let model = model_literal(model_id);
        let rows = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "WITH mine AS (SELECT {vector} AS v FROM face_assignment fa \
                 JOIN face_embedding e ON e.detection_id = fa.detection_id AND e.model_id = {model} \
                 WHERE fa.person_id = $1 ORDER BY e.norm DESC LIMIT 5), \
             near AS (SELECT n.person_id, n.similarity FROM mine m CROSS JOIN LATERAL ( \
                 SELECT fa.person_id, 1 - ({vector} <=> m.v) AS similarity \
                 FROM face_embedding e JOIN face_assignment fa ON fa.detection_id = e.detection_id \
                 WHERE e.model_id = {model} AND fa.person_id <> $1 \
                 ORDER BY {vector} <=> m.v LIMIT 200) n) \
             SELECT n.person_id, max(n.similarity)::real FROM near n \
             WHERE NOT EXISTS (SELECT 1 FROM person_constraint c WHERE c.kind = 'never_merge' \
                 AND ((c.person_id = $1 AND c.other_person_id = n.person_id) \
                   OR (c.person_id = n.person_id AND c.other_person_id = $1))) \
             GROUP BY n.person_id ORDER BY 2 DESC LIMIT $2"
        )))
        .bind(person_id)
        .bind(limit)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(rows)
    }

    /// The face a person is shown by; `None` goes back to the best one.
    pub async fn set_person_cover(
        &self,
        person_id: Uuid,
        detection_id: Option<Uuid>,
    ) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        // After a count of the people that runs now: its rows are the ones
        // this cover is written into.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext('person_summary'))")
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE person SET cover_detection_id = $2 WHERE id = $1")
            .bind(person_id)
            .bind(detection_id)
            .execute(&mut *tx)
            .await?;
        // The count kept of the people follows: the face chosen is written
        // into it; going back to the best face counts again.
        if detection_id.is_some() {
            sqlx::query(
                "UPDATE person_summary s \
                 SET detection_id = d.id, asset_id = d.asset_id, bbox_norm = d.bbox_norm \
                 FROM face_detection d WHERE d.id = $2 AND s.person_id = $1",
            )
            .bind(person_id)
            .bind(detection_id)
            .execute(&mut *tx)
            .await?;
        } else {
            sqlx::query("UPDATE person_summary_state SET status = 'stale' WHERE status <> 'stale'")
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// The event that holds the photo: its folder and its first and last
    /// capture.
    pub async fn event_span(
        &self,
        asset_id: Uuid,
    ) -> Result<Option<(String, Option<DateTime<Utc>>, Option<DateTime<Utc>>)>> {
        Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "WITH {events}, mine AS (SELECT event FROM photo_event WHERE asset_id = $1) \
             SELECT regexp_replace(m.event, '#[0-9]+$', ''), min(pe.capture_ts), max(pe.capture_ts) \
             FROM mine m JOIN photo_event pe ON pe.event = m.event GROUP BY m.event",
            events = photo_event_cte_of("$1")
        )))
        .bind(asset_id)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// What a face's crop is cut from, in one read: the detection's photo and
    /// its file, its box, whether its stored previews were written from a
    /// develop, whose frame the box is not on, and whether the crop is worth
    /// keeping on disk. It always is on a catalog of few people. On a large
    /// one only for the face of a person with a name, a cover chosen by hand,
    /// or met in more than two events by the count kept of the people: a
    /// stranger's is cut again when looked at.
    pub async fn face_crop_source(&self, detection_id: Uuid) -> Result<Option<FaceCropSource>> {
        Ok(sqlx::query_as(
            "SELECT d.asset_id, d.bbox_norm, \
                 EXISTS (SELECT 1 FROM ingest_status st \
                     WHERE st.asset_id = d.asset_id AND st.stage = $3 \
                       AND st.state = 'done') AS developed, \
                 (SELECT f.path FROM asset a JOIN file f ON f.asset_id = a.id \
                  WHERE a.id = d.asset_id \
                  ORDER BY (f.id = a.primary_file_id) DESC, f.kind LIMIT 1) AS path, \
                 ((SELECT count(*) FROM person) <= $2 \
                  OR EXISTS (SELECT 1 FROM face_assignment fa \
                      JOIN person p ON p.id = fa.person_id \
                      LEFT JOIN person_summary s ON s.person_id = p.id \
                      WHERE fa.detection_id = d.id \
                        AND (p.name IS NOT NULL OR p.cover_detection_id IS NOT NULL \
                             OR s.events > 2))) AS keeps \
             FROM face_detection d WHERE d.id = $1",
        )
        .bind(detection_id)
        .bind(STRANGERS_ABOVE_PEOPLE)
        .bind(crate::previews::DEVELOP_PREVIEW_STAGE)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// The person's faces in `scope`, in capture order.
    pub async fn person_faces(&self, person_id: Uuid, scope: &PeopleScope) -> Result<Vec<FaceRef>> {
        // The whole catalog needs no events: the person's index is enough.
        let sql = if scope.is_catalog() {
            "WITH scoped AS (SELECT a.id AS asset_id, a.capture_ts FROM asset a \
                 WHERE a.id IN (SELECT d.asset_id FROM face_assignment fa \
                     JOIN face_detection d ON d.id = fa.detection_id WHERE fa.person_id = $6)) \
             SELECT d.id, d.asset_id, d.bbox_norm FROM scoped s \
             JOIN face_detection d ON d.asset_id = s.asset_id \
             JOIN face_assignment fa ON fa.detection_id = d.id \
             WHERE fa.person_id = $6 \
             ORDER BY s.capture_ts NULLS LAST, d.id"
                .to_string()
        } else {
            format!(
                "{scoped} \
             SELECT d.id, d.asset_id, d.bbox_norm FROM scoped s \
             JOIN face_detection d ON d.asset_id = s.asset_id \
             JOIN face_assignment fa ON fa.detection_id = d.id \
             WHERE fa.person_id = $6 \
             ORDER BY s.capture_ts NULLS LAST, d.id",
                scoped = scoped_sql()
            )
        };
        let rows: Vec<(Uuid, Uuid, Vec<f32>)> =
            bind_scope(sqlx::query_as(sqlx::AssertSqlSafe(sql)), scope)
                .bind(person_id)
                .fetch_all(&self.pool)
                .await?;
        Ok(rows
            .into_iter()
            .map(|(detection_id, asset_id, bbox_norm)| FaceRef {
                detection_id,
                asset_id,
                bbox_norm,
            })
            .collect())
    }

    /// Who the detection is.
    pub async fn detection_person(&self, detection_id: Uuid) -> Result<Option<FacePerson>> {
        let row: Option<(Uuid, Option<String>, String, bool)> = sqlx::query_as(
            "SELECT fa.person_id, p.name, fa.source, p.hidden FROM face_assignment fa \
             JOIN person p ON p.id = fa.person_id WHERE fa.detection_id = $1",
        )
        .bind(detection_id)
        .fetch_optional(&self.pool)
        .await?;
        match row {
            Some((person_id, name, source, hidden)) => {
                face_person(Some(person_id), name, Some(source), hidden)
            }
            None => Ok(None),
        }
    }

    /// The photo's faces from `detector_id` and the boxes the user drew,
    /// highest score first, each with who it is; a box the user said holds
    /// no face is left out.
    pub async fn photo_faces(&self, asset_id: Uuid, detector_id: &str) -> Result<Vec<PhotoFace>> {
        let rows = sqlx::query_as::<_, PhotoFaceRow>(
            "SELECT d.id AS detection_id, d.bbox_norm, d.score, d.is_manual, \
                    fa.person_id, p.name, fa.source, p.hidden \
             FROM face_detection d \
             LEFT JOIN face_assignment fa ON fa.detection_id = d.id \
             LEFT JOIN person p ON p.id = fa.person_id \
             WHERE d.asset_id = $1 AND (d.detector_id = $2 OR d.is_manual) \
             ORDER BY d.score DESC, d.id",
        )
        .bind(asset_id)
        .bind(detector_id)
        .fetch_all(&self.pool)
        .await?;
        let not_faces: Vec<(Vec<f32>,)> = sqlx::query_as(
            "SELECT bbox_norm FROM person_constraint WHERE asset_id = $1 AND kind = 'not_a_face'",
        )
        .bind(asset_id)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .filter(|row| {
                !not_faces
                    .iter()
                    .any(|(bbox,)| box_iou(bbox, &row.bbox_norm) >= ANCHOR_IOU)
            })
            .map(|row| {
                Ok(PhotoFace {
                    person: face_person(
                        row.person_id,
                        row.name,
                        row.source,
                        row.hidden.unwrap_or(false),
                    )?,
                    detection_id: row.detection_id,
                    bbox_norm: row.bbox_norm,
                    score: row.score,
                    is_manual: row.is_manual,
                })
            })
            .collect()
    }

    /// Merge `from` into `into`: its faces move, held there as the user's
    /// (a later grouping keeps them with `into`), its confirmations and
    /// rejections follow, a "two different people" between them goes, and the
    /// moved faces are recorded so [`Store::undo_people_merge`] can move them
    /// back. The emptied person stays until forgotten.
    pub async fn merge_people(&self, into: Uuid, from: Uuid) -> Result<Uuid> {
        if into == from {
            return Err(CatalogError::Invalid(
                "a person cannot merge into itself".to_string(),
            ));
        }
        let mut tx = self.pool.begin().await?;
        let (found,): (i64,) = sqlx::query_as("SELECT count(*) FROM person WHERE id = ANY($1)")
            .bind([into, from])
            .fetch_one(&mut *tx)
            .await?;
        if found != 2 {
            return Err(CatalogError::Invalid(format!("no person {into} or {from}")));
        }
        let moved: Vec<(Uuid,)> = sqlx::query_as(
            "UPDATE face_assignment SET person_id = $1, source = 'user_confirmed' \
             WHERE person_id = $2 RETURNING detection_id",
        )
        .bind(into)
        .bind(from)
        .fetch_all(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE person_constraint SET person_id = $1 \
             WHERE person_id = $2 AND kind IN ('confirm', 'reject')",
        )
        .bind(into)
        .bind(from)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "DELETE FROM person_constraint WHERE kind = 'never_merge' \
             AND ((person_id = $1 AND other_person_id = $2) OR (person_id = $2 AND other_person_id = $1))",
        )
        .bind(into)
        .bind(from)
        .execute(&mut *tx)
        .await?;
        let id = Uuid::now_v7();
        let detections: Vec<Uuid> = moved.into_iter().map(|(detection,)| detection).collect();
        sqlx::query(
            "INSERT INTO merge_history (id, into_person, from_person, detection_ids) \
             VALUES ($1, $2, $3, $4)",
        )
        .bind(id)
        .bind(into)
        .bind(from)
        .bind(&detections)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        self.people_changed().await?;
        Ok(id)
    }

    /// Undo a merge: the faces it moved that are still with the person they
    /// went to, and their confirmations, go back.
    pub async fn undo_people_merge(&self, merge_id: Uuid) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        let merge: Option<(Uuid, Uuid, Vec<Uuid>)> = sqlx::query_as(
            "SELECT into_person, from_person, detection_ids FROM merge_history WHERE id = $1",
        )
        .bind(merge_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((into, from, detections)) = merge else {
            return Err(CatalogError::Invalid(format!("no merge {merge_id}")));
        };
        // A grouping removes a person left without faces; the undo needs it.
        sqlx::query("INSERT INTO person (id) VALUES ($1) ON CONFLICT (id) DO NOTHING")
            .bind(from)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "UPDATE face_assignment SET person_id = $3, source = 'auto' \
             WHERE detection_id = ANY($1) AND person_id = $2",
        )
        .bind(&detections)
        .bind(into)
        .bind(from)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE person_constraint c SET person_id = $3 FROM face_detection d \
             WHERE d.id = ANY($1) AND c.kind = 'confirm' AND c.person_id = $2 \
               AND c.asset_id = d.asset_id AND c.bbox_norm = d.bbox_norm",
        )
        .bind(&detections)
        .bind(into)
        .bind(from)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM merge_history WHERE id = $1")
            .bind(merge_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        self.people_changed().await?;
        Ok(())
    }

    /// "Not this person": each face leaves its person, with a rejection on
    /// its photo and box that the grouping keeps.
    pub async fn reject_faces(&self, detection_ids: &[Uuid]) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO person_constraint (id, kind, person_id, asset_id, bbox_norm) \
             SELECT gen_random_uuid(), 'reject', fa.person_id, d.asset_id, d.bbox_norm \
             FROM face_assignment fa JOIN face_detection d ON d.id = fa.detection_id \
             WHERE fa.detection_id = ANY($1)",
        )
        .bind(detection_ids)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "DELETE FROM person_constraint c USING face_assignment fa, face_detection d \
             WHERE fa.detection_id = ANY($1) AND d.id = fa.detection_id AND c.kind = 'confirm' \
               AND c.person_id = fa.person_id AND c.asset_id = d.asset_id AND c.bbox_norm = d.bbox_norm",
        )
        .bind(detection_ids)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM face_assignment WHERE detection_id = ANY($1)")
            .bind(detection_ids)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        self.people_changed().await?;
        Ok(())
    }

    /// "Not a face": the boxes leave their people and the grouping, by a
    /// mark on their photo and box.
    pub async fn mark_not_faces(&self, detection_ids: &[Uuid]) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO person_constraint (id, kind, asset_id, bbox_norm) \
             SELECT gen_random_uuid(), 'not_a_face', d.asset_id, d.bbox_norm \
             FROM face_detection d WHERE d.id = ANY($1)",
        )
        .bind(detection_ids)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "DELETE FROM person_constraint c USING face_detection d \
             WHERE d.id = ANY($1) AND c.kind = 'confirm' \
               AND c.asset_id = d.asset_id AND c.bbox_norm = d.bbox_norm",
        )
        .bind(detection_ids)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM face_assignment WHERE detection_id = ANY($1)")
            .bind(detection_ids)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        self.people_changed().await?;
        Ok(())
    }

    /// "Two different people": the grouping never joins them.
    pub async fn keep_people_apart(&self, a: Uuid, b: Uuid) -> Result<()> {
        if a == b {
            return Err(CatalogError::Invalid(
                "a person cannot be kept apart from itself".to_string(),
            ));
        }
        sqlx::query(
            "INSERT INTO person_constraint (id, kind, person_id, other_person_id) \
             SELECT $1, 'never_merge', $2, $3 WHERE NOT EXISTS (SELECT 1 FROM person_constraint \
                 WHERE kind = 'never_merge' AND ((person_id = $2 AND other_person_id = $3) \
                                               OR (person_id = $3 AND other_person_id = $2)))",
        )
        .bind(Uuid::now_v7())
        .bind(a)
        .bind(b)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Erase the vectors of the photos in `scope` (every photo with an empty
    /// one) and their recognition and grouping marks, so recognition reads
    /// them again; people, names and assignments stay. Returns the vectors
    /// erased.
    pub async fn delete_face_vectors(&self, scope: &FacesScope) -> Result<u64> {
        let mut tx = self.pool.begin().await?;
        let photos: Vec<(Uuid,)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT a.id FROM asset a JOIN file f ON f.id = a.primary_file_id \
             WHERE f.kind IN {PHOTO_KINDS_SQL} AND {scope}",
            scope = scope_sql(1)
        )))
        .bind(scope_folders(scope))
        .bind(&scope.collections)
        .fetch_all(&mut *tx)
        .await?;
        let photos: Vec<Uuid> = photos.into_iter().map(|(id,)| id).collect();
        let deleted = sqlx::query(
            "DELETE FROM face_embedding e USING face_detection d \
             WHERE d.id = e.detection_id AND d.asset_id = ANY($1)",
        )
        .bind(&photos)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "DELETE FROM ingest_status WHERE asset_id = ANY($1) \
             AND (starts_with(stage, $2) OR starts_with(stage, $3))",
        )
        .bind(&photos)
        .bind(format!("{FACES_STAGE_PREFIX}embed:"))
        .bind(format!("{FACES_STAGE_PREFIX}group:"))
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(deleted.rows_affected())
    }
}
