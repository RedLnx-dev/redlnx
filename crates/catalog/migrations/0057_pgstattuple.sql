-- classification: derived-cheap (an extension the catalog optimize reads).
--
-- pgstattuple measures the dead space of a table without reading all of it,
-- which is what the optimize offers to reclaim. A PostgreSQL build without it
-- still opens the catalog: the optimize then estimates from the statistics.
DO $$
BEGIN
    CREATE EXTENSION IF NOT EXISTS pgstattuple;
EXCEPTION WHEN OTHERS THEN
    RAISE WARNING 'pgstattuple is not available: %', SQLERRM;
END
$$;
