-- Failure classes + capped transient retry on the shared stage
-- queue. Additive only. Terminal states stay explicit in `state`:
--   done            — success, never re-elected
--   failed:<reason> — terminal failure, never re-elected
--   retry:<reason>  — transient failure below the retry cap: non-terminal, so
--                     the existing NOT-EXISTS claims re-elect it untouched.
-- `failure_class` is 'transient' | 'permanent' for rows written by the retry
-- helper; NULL marks every failed row written before it, which therefore can
-- never be resurrected by the retry machinery.
ALTER TABLE ingest_status
    ADD COLUMN IF NOT EXISTS failure_class text,
    ADD COLUMN IF NOT EXISTS retry_count integer NOT NULL DEFAULT 0;
