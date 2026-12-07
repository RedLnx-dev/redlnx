ALTER TABLE lrcat_sync_run DROP CONSTRAINT lrcat_sync_run_status_check;
ALTER TABLE lrcat_sync_run ADD CONSTRAINT lrcat_sync_run_status_check
    CHECK (status IN ('draft', 'prepared', 'applied', 'undone', 'stale', 'failed', 'cancelled'));
ALTER TABLE lrcat_sync_run ADD COLUMN error text;
