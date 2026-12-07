-- classification: derived-machine (a sync's undo on this machine: the files
-- it overwrote, as they were; losing it loses the undo of that sync, never a
-- photo or an edit).
--
-- One row per sidecar or collection file an applied sync wrote, with the bytes
-- it held before; NULL `prior` is a file the sync created, which undo removes.
-- Kept out of the run's jsonb result: a large sync's sidecars overrun jsonb's
-- size limit.
CREATE TABLE lrcat_sync_file_backup (
    run_id uuid  NOT NULL REFERENCES lrcat_sync_run(id) ON DELETE CASCADE,
    path   text  NOT NULL,
    prior  bytea,
    PRIMARY KEY (run_id, path)
);
