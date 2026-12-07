-- The cull evidence behind cull_score: technical signals, scene assist and face
-- evidence as one versioned JSON record (`schema` field), so the cull session
-- and the Library auto-cull evaluate exactly what the backfill measured. Rows
-- scored before this column exist stay readable and are re-elected by the
-- semantic stage.
ALTER TABLE semantic ADD COLUMN IF NOT EXISTS cull_evidence jsonb;
