-- classification: canonical-on-catalog (the photographer split a RAW from its
-- camera JPEG or HEIC: catalog metadata, it never touches an XMP or a file).
--
-- A pair unstacked by hand, which the rescan does not stack again. A photo that
-- leaves the catalog takes its row with it; stacking the two again by hand
-- removes it.
CREATE TABLE raw_pair_separated (
    raw_asset_id   uuid NOT NULL REFERENCES asset (id) ON DELETE CASCADE,
    image_asset_id uuid NOT NULL REFERENCES asset (id) ON DELETE CASCADE,
    PRIMARY KEY (raw_asset_id, image_asset_id)
);
