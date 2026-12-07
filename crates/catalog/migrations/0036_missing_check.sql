-- The missing-files check, kept between runs.
--
-- `folder_check` holds, per catalogued folder, the folder's own modification
-- time when it was last listed. Adding, deleting or renaming an entry moves
-- that time on NTFS, APFS, ext4 and the like, so a re-check lists only the
-- folders whose time moved; NULL means "always list" (a folder that was gone,
-- or a volume such as FAT/exFAT whose folder times are not kept).
--
-- `file_missing` is the answer: the primary files the last listing of their
-- folder did not hold, since when. The review opens on it after a restart.
--
-- Both are derived and machine-local: losing them costs one full check.
CREATE TABLE folder_check (
    dir         text PRIMARY KEY,
    dir_mtime   timestamptz,
    checked_at  timestamptz NOT NULL
);

CREATE TABLE file_missing (
    file_id  uuid PRIMARY KEY REFERENCES file (id) ON DELETE CASCADE,
    since    timestamptz NOT NULL
);
