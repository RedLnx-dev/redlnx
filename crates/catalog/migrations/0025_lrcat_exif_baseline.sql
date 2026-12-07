-- Baseline for the EXIF/keyword sync category: what the lrcat catalog said about a
-- photo the last time it was synced. Without it the delta has only two legs
-- (local, incoming) and every divergence is indistinguishable from an edit the
-- photographer made in RedLnx — which is exactly the case the conflict policy
-- exists to protect (native first; an lrcat value never overwrites implicitly).
-- NULL means "never synced": the planner then treats a non-empty local value as
-- native and surfaces a conflict instead of overwriting it.
ALTER TABLE catalog_asset_source
    ADD COLUMN baseline_exif jsonb;
