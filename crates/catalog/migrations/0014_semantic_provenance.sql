-- The `semantic` table (frozen in 0001, so far unwritten) gains
-- the backfill-job columns — NIMA scores, score provenance (model hash) and
-- compute time. Additive; axis_scores/mood/scene_attributes/cull_score stay.
-- Schema is extension-oriented on purpose: stats-derived facets (e.g.
-- "underexposed") will land here as further columns, not in a new table.
ALTER TABLE semantic
    ADD COLUMN IF NOT EXISTS nima_aesthetic real,
    ADD COLUMN IF NOT EXISTS nima_technical real,
    ADD COLUMN IF NOT EXISTS model_hash text,
    ADD COLUMN IF NOT EXISTS computed_at timestamptz;
