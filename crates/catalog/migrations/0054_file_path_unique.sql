-- classification: derived-cheap (an index).
--
-- One file row per path is the ingress idempotence key, and the import, the
-- hot folder, the auto-import and the trash restore register paths at once:
-- without a constraint two of them can make two photos of one file. The path
-- index becomes unique. A catalog that already holds such pairs keeps opening
-- on the plain index: refusing to open it would lose more than the pair.
DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM file GROUP BY path HAVING count(*) > 1) THEN
        DROP INDEX IF EXISTS file_path_idx;
        -- text_pattern_ops: the folder moves match a prefix byte-wise
        -- (~>=~ / ~<~), which the default opclass under the cluster's libc
        -- collation cannot serve; equality uses this index all the same.
        CREATE UNIQUE INDEX file_path_idx ON file (path text_pattern_ops);
    ELSE
        RAISE WARNING 'file paths are not unique yet; the unique index is not built';
    END IF;
END
$$;
