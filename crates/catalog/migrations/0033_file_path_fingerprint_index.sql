-- Exact lookups on `file` by path (import idempotence, relocate ownership,
-- collection membership, cull/auto-crop joins) and by content fingerprint
-- (import duplicate scan, relink sweep, relocate by content) were sequential
-- scans of the whole table: one per imported photo on a large catalog.
CREATE INDEX file_path_idx ON file (path);
CREATE INDEX file_content_fingerprint_idx ON file (content_fingerprint);
