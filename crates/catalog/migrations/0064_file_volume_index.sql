-- classification: derived-cheap (two indexes).
--
-- The volume a file sits on, read off its path: a drive letter, a network
-- share or a mount under the usual roots, in lower case with forward slashes;
-- anything else is the system disk. The work queues take the volumes in turn
-- and read each one's next photos off this index, so a page costs what it
-- returns: ordering every waiting photo by its volume took 2.3 s a page on
-- 285k photos. ingest.rs spells the same expression (VOLUME_SQL).
CREATE INDEX file_volume_asset_idx ON file (
    (coalesce(substring(replace(lower(path), '\', '/') from '^(//[^/]+/[^/]+/|[a-z]:/|/volumes/[^/]+/|/media/[^/]+/[^/]+/|/run/media/[^/]+/[^/]+/|/mnt/[^/]+/)'), '/')),
    asset_id
);

-- From a file to the photo it is the primary file of.
CREATE INDEX asset_primary_file_idx ON asset (primary_file_id);
