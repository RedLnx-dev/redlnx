-- classification: derived-cheap (index of the photos' IPTC fields; rows
-- imported from an lrcat without sidecars are also carried in catalog backups).
--
-- fields: the values by the field key of `redlnx_xmp::read_iptc`.
-- search_text / creator / city / caption / copyright: lowercased NFC space-
-- prefixed word lists, length-capped so partial-word pg_trgm GIN indexes stay
-- bounded even on very long captions. Partial indexes (`WHERE col <> ''`) stay
-- empty on catalogs without IPTC rows and skip absent fields.
-- in_xmp: false while no XMP holds the fields (imported lrcat or merged
-- duplicate); the photo's first edit writes them all. A photo whose fields were
-- all taken out keeps an empty row (`fields = '{}'`, `in_xmp = true`), which
-- imports and background backfills leave untouched.
CREATE EXTENSION IF NOT EXISTS pg_trgm;

CREATE TABLE iptc (
    asset_id    uuid PRIMARY KEY REFERENCES asset (id) ON DELETE CASCADE,
    fields      jsonb NOT NULL,
    search_text text NOT NULL DEFAULT '',
    creator     text NOT NULL DEFAULT '',
    city        text NOT NULL DEFAULT '',
    caption     text NOT NULL DEFAULT '',
    copyright   text NOT NULL DEFAULT '',
    in_xmp      boolean NOT NULL
);

CREATE INDEX iptc_search_trgm_idx
    ON iptc USING gin (search_text gin_trgm_ops)
    WHERE search_text <> '';
CREATE INDEX iptc_creator_trgm_idx
    ON iptc USING gin (creator gin_trgm_ops)
    WHERE creator <> '';
CREATE INDEX iptc_city_trgm_idx
    ON iptc USING gin (city gin_trgm_ops)
    WHERE city <> '';
CREATE INDEX iptc_caption_trgm_idx
    ON iptc USING gin (caption gin_trgm_ops)
    WHERE caption <> '';
CREATE INDEX iptc_copyright_trgm_idx
    ON iptc USING gin (copyright gin_trgm_ops)
    WHERE copyright <> '';

-- Resumable post-import background pass for compressed lrcat XMP packets and
-- missing structured IPTC rows, plus the per-photo structured IPTC sync baseline.
ALTER TABLE catalog_source
    ADD COLUMN iptc_xmp_cursor bigint NOT NULL DEFAULT 0,
    ADD COLUMN iptc_xmp_done   boolean NOT NULL DEFAULT false;

ALTER TABLE catalog_asset_source
    ADD COLUMN baseline_iptc jsonb;
