-- Filename search: prefix lookups on the lowercased basename
-- of file.path ("dscf0001" → DSCF0001.RAF). text_pattern_ops so the
-- LIKE 'stem%' prefix scan is index-served regardless of collation. The
-- expression must stay textually identical to the one the executor builds
-- in push_facet_conditions (store.rs), or the planner will not match it.
CREATE INDEX file_basename_idx
    ON file (LOWER(regexp_replace(path, '.*[/\\]', '')) text_pattern_ops);
