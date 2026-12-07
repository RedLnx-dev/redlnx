-- classification: derived-cheap (pure access-path acceleration; rebuildable by
-- REINDEX, carries no data).
--
-- The training sources look up each member's latest committed apply by asset
-- id, by photo path or by sidecar path; without an index on the last one every
-- member scanned the whole journal. A moved sidecar repoints its journal rows
-- by the same column.
CREATE INDEX batch_apply_journal_xmp_path_idx ON batch_apply_journal (xmp_path);
