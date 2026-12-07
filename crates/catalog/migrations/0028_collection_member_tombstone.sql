-- Membership survives a delete from disk: the record is marked, never destroyed
-- (contract `portable-folder-catalog-redlnx` §Addendum 20-07). The cascade from
-- `asset` takes the membership row with it, so the marker cannot hang off
-- asset_id: it is keyed the way the collection file keys members, fingerprint
-- first with the path as the fallback anchor.

ALTER TABLE collection_member ADD COLUMN added_ts timestamptz NOT NULL DEFAULT now();

CREATE TABLE collection_member_tombstone (
    collection_id uuid NOT NULL REFERENCES collection (id) ON DELETE CASCADE,
    path_hint     text NOT NULL,
    fingerprint   bytea,
    deleted_ts    timestamptz NOT NULL,
    PRIMARY KEY (collection_id, path_hint)
);

CREATE INDEX collection_member_tombstone_fingerprint_idx
    ON collection_member_tombstone (fingerprint);
