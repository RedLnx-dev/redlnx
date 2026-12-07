-- classification: canonical-on-file (the chosen cover travels in the
-- .redlnxcollection as a fingerprint+path member ref; this column is the hot
-- index. NULL = automatic cover: the most recent photo of the subtree.)
ALTER TABLE collection ADD COLUMN cover_asset_id uuid REFERENCES asset(id) ON DELETE SET NULL;
