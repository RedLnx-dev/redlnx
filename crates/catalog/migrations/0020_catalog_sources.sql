-- Additive provenance registry for independently imported external catalogs.
-- The catalog path identifies an import source; external ids are meaningful
-- only inside that source and therefore use composite primary keys.
CREATE TABLE catalog_source (
    id              uuid PRIMARY KEY,
    kind            text NOT NULL CHECK (kind IN ('lrcat')),
    normalized_path text NOT NULL UNIQUE,
    label           text NOT NULL,
    imported_ts     timestamptz NOT NULL DEFAULT now(),
    updated_ts      timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE catalog_asset_source (
    source_id              uuid NOT NULL REFERENCES catalog_source(id) ON DELETE CASCADE,
    external_image_id      bigint NOT NULL,
    asset_id               uuid NOT NULL REFERENCES asset(id) ON DELETE CASCADE,
    variant_id             uuid REFERENCES variant(id) ON DELETE SET NULL,
    observed_touch_seconds bigint,
    conflict_state         text NOT NULL DEFAULT 'none'
                           CHECK (conflict_state IN ('none', 'conflict')),
    PRIMARY KEY (source_id, external_image_id)
);
CREATE INDEX catalog_asset_source_asset_idx ON catalog_asset_source(asset_id);

CREATE TABLE catalog_collection_source (
    source_id              uuid NOT NULL REFERENCES catalog_source(id) ON DELETE CASCADE,
    external_collection_id bigint NOT NULL,
    collection_id          uuid NOT NULL REFERENCES collection(id) ON DELETE CASCADE,
    PRIMARY KEY (source_id, external_collection_id)
);
CREATE INDEX catalog_collection_source_collection_idx
    ON catalog_collection_source(collection_id);
