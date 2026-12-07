DROP INDEX IF EXISTS variant_one_elected_per_asset_idx;

ALTER TABLE variant
    DROP COLUMN IF EXISTS is_elected,
    DROP COLUMN IF EXISTS xmp_sync_pending;
