-- Native-vs-imported provenance: existing rows (all lrcat-imported today) are
-- backfilled 'lrcat'; the ongoing default is 'native' so only the lrcat import
-- (which binds origin explicitly) produces imported rows.
ALTER TABLE collection
    ADD COLUMN origin text NOT NULL DEFAULT 'lrcat'
    CHECK (origin IN ('lrcat', 'native'));
ALTER TABLE collection ALTER COLUMN origin SET DEFAULT 'native';
