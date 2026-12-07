-- classification: derived-cheap (pure access-path acceleration; rebuildable by
-- REINDEX, carries no data).
--
-- The import's duplicate check asks which of the incoming sizes the catalog
-- already holds before it reads any file; without an index every check
-- scanned the whole file table.
CREATE INDEX file_bytes_idx ON file (bytes);
