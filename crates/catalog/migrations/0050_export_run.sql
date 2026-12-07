-- classification: derived-machine (an export's ledger on this machine: what
-- it was asked to write, where, and which files are written; losing it loses
-- the resume of an interrupted export, never a photo or an edit).
--
-- One row per export run, one per (photo, target) file it writes. `request` is
-- the export as it was asked (photos, folder, targets, watermark), so a run cut
-- by a crash or a restart resumes with the same settings. `output_path` is
-- claimed before the file is written: a resume writes that name again instead
-- of adding a numbered copy. `fingerprint` is the photo's source and develop
-- when its file was written: a photo changed since is written again.
CREATE TABLE export_run (
    id         uuid PRIMARY KEY,
    created_at timestamptz NOT NULL DEFAULT now(),
    state      text NOT NULL,
    request    jsonb NOT NULL,
    error      text
);

CREATE TABLE export_run_item (
    run_id      uuid NOT NULL REFERENCES export_run (id) ON DELETE CASCADE,
    photo_index int NOT NULL,
    target_slot int NOT NULL,
    state       text NOT NULL DEFAULT 'pending',
    output_path text,
    fingerprint text,
    error       text,
    PRIMARY KEY (run_id, photo_index, target_slot)
);
