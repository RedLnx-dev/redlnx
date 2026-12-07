CREATE EXTENSION IF NOT EXISTS vector;

-- classification: canonical-on-file (identity graph; rebuildable from a filesystem
-- scan + sidecars. asset = the logical photo, survives move/rename)
CREATE TABLE asset (
    id              uuid PRIMARY KEY,
    primary_file_id uuid,
    capture_ts      timestamptz,
    created_ts      timestamptz NOT NULL DEFAULT now()
);

-- classification: canonical-on-file (physical files on disk; the truth is the file
-- itself. content_fingerprint reuses core::content_identity — do not reinvent the
-- hash; it is computed at ingest, stored here as raw bytes)
CREATE TABLE file (
    id                  uuid PRIMARY KEY,
    asset_id            uuid NOT NULL REFERENCES asset (id) ON DELETE CASCADE,
    kind                text NOT NULL CHECK (kind IN ('raw', 'dng', 'xmp', 'jpeg')),
    path                text NOT NULL,
    content_fingerprint bytea,
    bytes               bigint,
    mtime               timestamptz
);
CREATE INDEX file_asset_id_idx ON file (asset_id);

-- classification: canonical-on-file (edit identity; master is implicit, virtual_copy
-- + edits come from sidecars / our develop state. The develop is keyed variant_id)
CREATE TABLE variant (
    id       uuid PRIMARY KEY,
    asset_id uuid NOT NULL REFERENCES asset (id) ON DELETE CASCADE,
    kind     text NOT NULL CHECK (kind IN ('master', 'virtual_copy', 'edit')),
    label    text
);
CREATE INDEX variant_asset_id_idx ON variant (asset_id);

-- classification: canonical-on-file (indexed projection of on-file EXIF; the truth
-- lives in the RAW/XMP and is cheap to re-extract. The composite index answers the
-- query "make + focal range + iso" in ms at scale)
CREATE TABLE metadata (
    asset_id      uuid PRIMARY KEY REFERENCES asset (id) ON DELETE CASCADE,
    make          text,
    model         text,
    focal_length  real,
    iso           int,
    aperture      real,
    shutter_speed real,
    lens          text,
    width         int,
    height        int,
    orientation   int
);
CREATE INDEX metadata_make_focal_iso_idx ON metadata (make, focal_length, iso);

-- classification: canonical-on-file (rating / pick / reject bitfield; round-trips to
-- the XMP sidecar. Indexed for filter-by-flag)
CREATE TABLE ratings_flags (
    asset_id uuid PRIMARY KEY REFERENCES asset (id) ON DELETE CASCADE,
    flags    int NOT NULL DEFAULT 0
);
CREATE INDEX ratings_flags_flags_idx ON ratings_flags (flags);

-- classification: canonical-on-file (organizational membership; closure table
-- for O(1) subtree queries)
CREATE TABLE collection (
    id        uuid PRIMARY KEY,
    parent_id uuid REFERENCES collection (id) ON DELETE CASCADE,
    name      text NOT NULL
);

CREATE TABLE collection_closure (
    ancestor   uuid NOT NULL REFERENCES collection (id) ON DELETE CASCADE,
    descendant uuid NOT NULL REFERENCES collection (id) ON DELETE CASCADE,
    depth      int  NOT NULL,
    PRIMARY KEY (ancestor, descendant)
);

CREATE TABLE collection_member (
    collection_id uuid NOT NULL REFERENCES collection (id) ON DELETE CASCADE,
    asset_id      uuid NOT NULL REFERENCES asset (id) ON DELETE CASCADE,
    PRIMARY KEY (collection_id, asset_id)
);

-- classification: canonical-on-file (user stacking; pick_asset_id is the chosen
-- representative)
CREATE TABLE stack (
    id            uuid PRIMARY KEY,
    pick_asset_id uuid REFERENCES asset (id) ON DELETE SET NULL
);

CREATE TABLE stack_member (
    stack_id uuid NOT NULL REFERENCES stack (id) ON DELETE CASCADE,
    asset_id uuid NOT NULL REFERENCES asset (id) ON DELETE CASCADE,
    PRIMARY KEY (stack_id, asset_id)
);

-- classification: canonical-on-file (keyword hierarchy; round-trips to the sidecar)
CREATE TABLE keyword (
    id        uuid PRIMARY KEY,
    parent_id uuid REFERENCES keyword (id) ON DELETE CASCADE,
    name      text NOT NULL
);

CREATE TABLE asset_keyword (
    asset_id   uuid NOT NULL REFERENCES asset (id) ON DELETE CASCADE,
    keyword_id uuid NOT NULL REFERENCES keyword (id) ON DELETE CASCADE,
    PRIMARY KEY (asset_id, keyword_id)
);

-- classification: canonical-on-file (geotag; from EXIF or manual, round-trips)
CREATE TABLE gps (
    asset_id uuid PRIMARY KEY REFERENCES asset (id) ON DELETE CASCADE,
    lat      double precision,
    lon      double precision
);

-- classification: canonical-on-file (non-destructive develop / history stack, keyed
-- variant_id; round-trips to the sidecar)
CREATE TABLE develop (
    variant_id  uuid PRIMARY KEY REFERENCES variant (id) ON DELETE CASCADE,
    adjustments jsonb
);

-- classification: derived-costly (hours of GPU; not a cache but an asset to back up.
-- model_id is explicit for model evolution: a new model = new rows, old index serves
-- until the new one is ready. no HNSW index yet, created at population)
CREATE TABLE embedding (
    asset_id  uuid NOT NULL REFERENCES asset (id) ON DELETE CASCADE,
    model_id  text NOT NULL,
    embedding vector(512),
    PRIMARY KEY (asset_id, model_id)
);

-- classification: derived-costly (face detect + embed; cluster_id assigned later)
CREATE TABLE face (
    id         uuid PRIMARY KEY,
    asset_id   uuid NOT NULL REFERENCES asset (id) ON DELETE CASCADE,
    bbox       jsonb,
    embedding  vector(512),
    cluster_id uuid
);
CREATE INDEX face_asset_id_idx ON face (asset_id);

-- classification: derived-costly (our editorial layer — axes / mood / scene / cull;
-- recomputable but expensive)
CREATE TABLE semantic (
    asset_id         uuid PRIMARY KEY REFERENCES asset (id) ON DELETE CASCADE,
    axis_scores      jsonb,
    mood             jsonb,
    scene_attributes jsonb,
    cull_score       real
);

-- classification: derived-cheap (per-asset per-stage ingest progress; resumable
-- (§0.4). Rebuildable by re-scanning — gains a policy dimension later)
CREATE TABLE ingest_status (
    asset_id   uuid NOT NULL REFERENCES asset (id) ON DELETE CASCADE,
    stage      text NOT NULL,
    state      text NOT NULL,
    updated_ts timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (asset_id, stage)
);
