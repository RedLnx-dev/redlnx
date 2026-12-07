-- classification: derived-costly (face_scan, face_detection, face_embedding,
-- face_assignment: what the faces job found, recognized and grouped, rebuilt
-- by scanning again); authoritative (person, person_constraint,
-- merge_history: the people, the corrections and the merges of the user).
--
-- The face table of 0001 had no writer and no reader.
DROP TABLE face;

-- One detector's pass over a photo. A scan with no detection beside it
-- records that the photo was seen and holds no face. frame_w and frame_h are
-- the oriented frame the detector read.
CREATE TABLE face_scan (
    asset_id    uuid NOT NULL REFERENCES asset (id) ON DELETE CASCADE,
    detector_id text NOT NULL,
    frame_w     integer NOT NULL,
    frame_h     integer NOT NULL,
    scanned_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (asset_id, detector_id)
);

-- Coordinates are normalized to the whole photo, oriented and before its
-- crop. bbox_norm is x, y, width, height; landmarks_norm the x, y of the eye
-- on the image's left, the eye on its right, the nose tip, the mouth corner
-- on the left and the one on the right. yaw is in degrees, from the five
-- points; eye_px the distance between the eyes in the scan's frame. A manual
-- detection is a box the user drew: it has no points, and a new scan keeps
-- it.
CREATE TABLE face_detection (
    id             uuid PRIMARY KEY,
    asset_id       uuid NOT NULL REFERENCES asset (id) ON DELETE CASCADE,
    detector_id    text NOT NULL,
    bbox_norm      real[] NOT NULL CHECK (cardinality(bbox_norm) = 4),
    landmarks_norm real[] CHECK (cardinality(landmarks_norm) = 10),
    score          real NOT NULL,
    yaw            real,
    eye_px         real,
    is_manual      boolean NOT NULL DEFAULT false
);
CREATE INDEX face_detection_asset_id_idx ON face_detection (asset_id, detector_id);

-- One recognizer's vector of a detection, of unit length; norm is its length
-- before the normalization, the recognizer's own measure of the face's
-- quality. Any dimension, no HNSW index.
CREATE TABLE face_embedding (
    detection_id uuid NOT NULL REFERENCES face_detection (id) ON DELETE CASCADE,
    model_id     text NOT NULL,
    embedding    halfvec NOT NULL,
    norm         real NOT NULL,
    PRIMARY KEY (detection_id, model_id)
);
CREATE INDEX face_embedding_model_id_idx ON face_embedding (model_id);

CREATE TABLE person (
    id         uuid PRIMARY KEY,
    name       text,
    hidden     boolean NOT NULL DEFAULT false,
    created_ts timestamptz NOT NULL DEFAULT now()
);

-- Who a detection is. A regrouping rewrites only its own rows (auto); a
-- user's row is user_confirmed (a grouping the user approved) or user_manual
-- (a face the user placed), each kept with its confirm constraint.
CREATE TABLE face_assignment (
    detection_id uuid PRIMARY KEY REFERENCES face_detection (id) ON DELETE CASCADE,
    person_id    uuid NOT NULL REFERENCES person (id) ON DELETE CASCADE,
    source       text NOT NULL CHECK (source IN ('auto', 'user_confirmed', 'user_manual'))
);
CREATE INDEX face_assignment_person_id_idx ON face_assignment (person_id);

-- A correction held by the photo and the box rather than by a detection: it
-- outlives a new scan and a new recognizer, and finds its detection again by
-- IoU >= 0.45. confirm: the face is person_id; reject: it is not person_id;
-- not_a_face: the box holds no face; never_merge: person_id and
-- other_person_id stay apart, with no photo.
CREATE TABLE person_constraint (
    id              uuid PRIMARY KEY,
    kind            text NOT NULL CHECK (kind IN ('confirm', 'reject', 'never_merge', 'not_a_face')),
    person_id       uuid REFERENCES person (id) ON DELETE CASCADE,
    other_person_id uuid REFERENCES person (id) ON DELETE CASCADE,
    asset_id        uuid REFERENCES asset (id) ON DELETE CASCADE,
    bbox_norm       real[] CHECK (cardinality(bbox_norm) = 4),
    created_ts      timestamptz NOT NULL DEFAULT now(),
    CHECK (CASE kind
        WHEN 'never_merge' THEN person_id IS NOT NULL AND other_person_id IS NOT NULL
            AND asset_id IS NULL AND bbox_norm IS NULL
        WHEN 'not_a_face' THEN person_id IS NULL AND other_person_id IS NULL
            AND asset_id IS NOT NULL AND bbox_norm IS NOT NULL
        ELSE person_id IS NOT NULL AND other_person_id IS NULL
            AND asset_id IS NOT NULL AND bbox_norm IS NOT NULL
    END)
);
CREATE INDEX person_constraint_person_id_idx ON person_constraint (person_id);
CREATE INDEX person_constraint_asset_id_idx ON person_constraint (asset_id);

-- A merge of from_person into into_person and the detections it moved, so it
-- can be undone. The emptied person stays until the user forgets it.
CREATE TABLE merge_history (
    id            uuid PRIMARY KEY,
    into_person   uuid NOT NULL REFERENCES person (id) ON DELETE CASCADE,
    from_person   uuid NOT NULL REFERENCES person (id) ON DELETE CASCADE,
    detection_ids uuid[] NOT NULL,
    ts            timestamptz NOT NULL DEFAULT now()
);
