-- classification: derived-machine (a folder this machine watches and the
-- files it has taken from it; losing it re-exports what the folder holds).
--
-- One hot folder: its new photos are imported, developed with `style_id` and
-- exported with `request` (the export dialog's settings, no photos). A file is
-- known by its content, so a rename, a repeated event or a restart never takes
-- it twice; `path` is where it was last seen.
CREATE TABLE hot_folder (
    id             int PRIMARY KEY DEFAULT 1 CHECK (id = 1),
    input_dir      text NOT NULL,
    style_id       text,
    style_strength real NOT NULL,
    request        jsonb NOT NULL,
    paused         boolean NOT NULL DEFAULT false
);

CREATE TABLE hot_folder_file (
    content_hash text PRIMARY KEY,
    path         text NOT NULL
);
