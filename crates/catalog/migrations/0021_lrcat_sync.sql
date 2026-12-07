-- One-way lrcat sync state. The source registry remains shared with the
-- multi-catalog import; this migration only adds stable lrcat identities,
-- category baselines, persisted scope and an auditable apply/undo run.
ALTER TABLE catalog_source
    ADD COLUMN scope_mode text NOT NULL DEFAULT 'union'
        CHECK (scope_mode IN ('union')),
    ADD COLUMN last_scanned_ts timestamptz,
    ADD COLUMN last_synced_ts timestamptz;

ALTER TABLE catalog_asset_source
    ADD COLUMN external_global_id text,
    ADD COLUMN observed_touch_count bigint,
    ADD COLUMN baseline_flags int,
    ADD COLUMN baseline_metadata jsonb,
    ADD COLUMN baseline_develop jsonb,
    ADD COLUMN baseline_develop_known boolean NOT NULL DEFAULT false,
    ADD COLUMN last_seen_ts timestamptz;

CREATE UNIQUE INDEX catalog_asset_source_global_idx
    ON catalog_asset_source(source_id, external_global_id)
    WHERE external_global_id IS NOT NULL;

ALTER TABLE catalog_collection_source
    DROP CONSTRAINT catalog_collection_source_collection_id_fkey,
    ALTER COLUMN collection_id DROP NOT NULL,
    ADD COLUMN baseline_name text,
    ADD COLUMN baseline_parent_external_id bigint,
    ADD COLUMN last_seen_ts timestamptz;
ALTER TABLE catalog_collection_source
    ADD CONSTRAINT catalog_collection_source_collection_id_fkey
    FOREIGN KEY (collection_id) REFERENCES collection(id) ON DELETE SET NULL;

CREATE TABLE catalog_source_scope (
    source_id   uuid NOT NULL REFERENCES catalog_source(id) ON DELETE CASCADE,
    scope_kind text NOT NULL CHECK (scope_kind IN ('folder', 'collection')),
    external_id text NOT NULL,
    PRIMARY KEY (source_id, scope_kind, external_id)
);

CREATE TABLE catalog_collection_member_source (
    source_id                    uuid NOT NULL REFERENCES catalog_source(id) ON DELETE CASCADE,
    external_collection_id      bigint NOT NULL,
    external_image_global_id    text NOT NULL,
    asset_id                     uuid NOT NULL REFERENCES asset(id) ON DELETE CASCADE,
    last_seen_ts                 timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (source_id, external_collection_id, external_image_global_id)
);
CREATE INDEX catalog_collection_member_source_asset_idx
    ON catalog_collection_member_source(asset_id);

CREATE TABLE lrcat_sync_run (
    id                   uuid PRIMARY KEY,
    source_id            uuid NOT NULL REFERENCES catalog_source(id) ON DELETE CASCADE,
    status               text NOT NULL CHECK (
        status IN ('draft', 'prepared', 'applied', 'undone', 'stale', 'failed')
    ),
    source_snapshot_hash text NOT NULL,
    plan                  jsonb NOT NULL,
    result                jsonb,
    created_ts            timestamptz NOT NULL DEFAULT now(),
    applied_ts            timestamptz,
    undone_ts             timestamptz
);
CREATE INDEX lrcat_sync_run_source_idx
    ON lrcat_sync_run(source_id, created_ts DESC);
