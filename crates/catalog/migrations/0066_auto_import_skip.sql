-- classification: derived-machine (what the watched folders leave out, and each
-- watched tree as its last listing found it, on this machine; losing it costs
-- one whole listing of each watched tree and lets exported and removed files
-- in again).
--
-- `export_destination`: folders an export wrote into. A watched folder leaves
-- out such a folder below it, with what is under it: an export is not a photo
-- to import.
--
-- `removed_file`: the files of the photos the user removed from the catalog,
-- with their size and modification time then. A watched folder does not take
-- back a file still at that path with that size and time; an import the user
-- starts does.
--
-- `auto_import_dir`: each directory of the tree watched from `root`, with its
-- modification time when the watch last listed it (the folder_check rule,
-- 0036), so the first pass of a session lists only the directories whose time
-- moved while the app was closed. It replaces `workspace_folder.seen_mtime`,
-- which held the watched folder's own time only.
CREATE TABLE export_destination (
    dir text PRIMARY KEY
);

INSERT INTO export_destination (dir)
SELECT DISTINCT dir FROM (
    SELECT request->>'outputDirectory' AS dir FROM hot_folder
    UNION ALL
    SELECT request->>'outputDirectory' FROM export_run
) used
WHERE dir <> '';

CREATE TABLE removed_file (
    path  text PRIMARY KEY,
    bytes bigint,
    mtime timestamptz
);

CREATE TABLE auto_import_dir (
    root  text NOT NULL,
    dir   text NOT NULL,
    mtime timestamptz NOT NULL,
    PRIMARY KEY (root, dir)
);

ALTER TABLE workspace_folder DROP COLUMN seen_mtime;
