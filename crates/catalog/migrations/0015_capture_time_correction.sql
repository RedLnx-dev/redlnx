-- Reversible per-photo capture-time correction. `asset.capture_ts` remains the
-- corrected instant consumed by timeline/query/culling; this table preserves
-- the imported baseline and cumulative provenance.
CREATE TABLE capture_time_correction (
    asset_id                 uuid PRIMARY KEY REFERENCES asset(id) ON DELETE CASCADE,
    original_capture_ts      timestamptz NOT NULL,
    corrected_capture_ts     timestamptz NOT NULL,
    total_shift_seconds      bigint NOT NULL DEFAULT 0,
    timezone_offset_minutes  integer NOT NULL DEFAULT 0 CHECK (timezone_offset_minutes BETWEEN -840 AND 840),
    updated_ts               timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE capture_time_correction_history (
    id                       bigserial PRIMARY KEY,
    asset_id                 uuid NOT NULL REFERENCES asset(id) ON DELETE CASCADE,
    before_capture_ts        timestamptz NOT NULL,
    after_capture_ts         timestamptz NOT NULL,
    applied_shift_seconds    bigint NOT NULL,
    timezone_offset_minutes  integer NOT NULL CHECK (timezone_offset_minutes BETWEEN -840 AND 840),
    applied_ts               timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX capture_time_correction_history_asset_idx
    ON capture_time_correction_history(asset_id, applied_ts DESC);
