-- Merge provenance is user-owned and travels with the catalog backup.
CREATE TABLE asset_lineage (
    derived_asset_id uuid NOT NULL REFERENCES asset(id) ON DELETE CASCADE,
    source_asset_id uuid REFERENCES asset(id) ON DELETE SET NULL,
    source_path text NOT NULL,
    ordinal integer NOT NULL CHECK (ordinal >= 0),
    role text NOT NULL CHECK (role = 'hdr'),
    recipe jsonb NOT NULL,
    engine_version text NOT NULL,
    -- Fingerprint relinking can coalesce source identities; preserve each input.
    PRIMARY KEY (derived_asset_id, ordinal),
    CHECK (derived_asset_id <> source_asset_id)
);
CREATE INDEX asset_lineage_source_idx ON asset_lineage(source_asset_id);
