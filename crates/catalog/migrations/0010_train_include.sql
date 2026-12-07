-- classification: canonical-on-catalog (training curation: the "include in
-- training" flag is catalog metadata and touches neither XMP nor user files.
-- Suggested collections may pre-set it, never confirm it on their own.)
ALTER TABLE collection ADD COLUMN train_include boolean NOT NULL DEFAULT false;

-- Folders are derived from file paths (no folder table), so the flag lives in
-- its own keyed-by-dir table.
CREATE TABLE train_folder (
    dir      text PRIMARY KEY,
    added_ts timestamptz NOT NULL DEFAULT now()
);
