ALTER TABLE variant
    ADD COLUMN sort_order int NOT NULL DEFAULT 0,
    ADD COLUMN origin text NOT NULL DEFAULT 'native'
        CHECK (origin IN ('native', 'lrcat', 'mixed')),
    ADD COLUMN origin_metadata jsonb NOT NULL DEFAULT '[]'::jsonb,
    ADD COLUMN updated_ts timestamptz NOT NULL DEFAULT now(),
    ADD COLUMN deleted_ts timestamptz,
    ADD COLUMN is_elected boolean NOT NULL DEFAULT false,
    ADD COLUMN xmp_sync_pending boolean NOT NULL DEFAULT false;

CREATE UNIQUE INDEX variant_one_elected_per_asset_idx
    ON variant(asset_id) WHERE is_elected AND deleted_ts IS NULL;
CREATE INDEX variant_live_asset_order_idx
    ON variant(asset_id, sort_order, id) WHERE deleted_ts IS NULL;
