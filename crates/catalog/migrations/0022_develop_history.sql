CREATE TABLE develop_history_step (
    step_id             text PRIMARY KEY,
    asset_id            uuid NOT NULL REFERENCES asset(id) ON DELETE CASCADE,
    variant_id          uuid NOT NULL REFERENCES variant(id) ON DELETE CASCADE,
    origin_source_id    uuid REFERENCES catalog_source(id) ON DELETE SET NULL,
    parent_step_id      text,
    sequence            bigint NOT NULL,
    occurred_ts         timestamptz NOT NULL,
    source              text NOT NULL CHECK (source IN ('user', 'import-lr', 'bridge')),
    label               text,
    external_step_id    text,
    adjustment_hash     text NOT NULL,
    adjustments         jsonb NOT NULL,
    step                jsonb NOT NULL
);

CREATE INDEX develop_history_step_variant_idx
    ON develop_history_step(variant_id, occurred_ts, sequence);
CREATE INDEX develop_history_step_origin_idx
    ON develop_history_step(origin_source_id, external_step_id)
    WHERE origin_source_id IS NOT NULL;
