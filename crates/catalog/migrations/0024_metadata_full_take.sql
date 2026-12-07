-- The chain already extracts these (common/src/types/metadata.rs); these columns
-- store them. Typed columns, not raw_tags: raw_tags stays an
-- unbounded map and out of the schema by decision.
-- Nullable and additive on purpose: every existing row keeps its meaning, and
-- NULL reads "never harvested", never "absent in the file".
ALTER TABLE metadata
    ADD COLUMN exposure_compensation real,
    ADD COLUMN flash                 boolean,
    ADD COLUMN metering_mode         text,
    ADD COLUMN white_balance         text,
    ADD COLUMN software              text,
    ADD COLUMN raw_format            text;

-- Altitude rides the same privacy gate as lat/lon: the column exists, the
-- writer only fills it when GPS indexing is on.
ALTER TABLE gps
    ADD COLUMN altitude_meters double precision;
