-- classification: canonical-on-file for `auto_import` (the workspace file lists
-- the folders it watches); derived-cheap for `seen_mtime`: the folder's own
-- modification time when the watch last listed it (the folder_check rule,
-- 0036), machine-local, NULL = list on the next tick.
ALTER TABLE workspace_folder
    ADD COLUMN auto_import boolean NOT NULL DEFAULT false,
    ADD COLUMN seen_mtime  timestamptz;
