-- classification: canonical-on-file (a workspace is a lens over the catalog,
-- decisions/library-workspaces-and-collections: the <id>.redlnxworkspace file in
-- the collections directory is the truth, these rows are its rebuildable index).
-- A photo belongs to a workspace by derivation (a file under one of its folders,
-- or a member of a collection subtree it names): no per-photo row, so one photo
-- sits in several workspaces. Style and recipe ids are kept without a foreign
-- key: both indexes are rebuilt from their own files, and an id that resolves
-- to nothing is ignored where it is used.
CREATE TABLE workspace (
    id                       uuid PRIMARY KEY,
    name                     text NOT NULL,
    genre                    text,
    style_id                 text,
    recipe_id                uuid,
    import_dir               text,
    import_collection_id     uuid REFERENCES collection (id) ON DELETE SET NULL,
    favourites_collection_id uuid REFERENCES collection (id) ON DELETE SET NULL,
    target_collection_id     uuid REFERENCES collection (id) ON DELETE SET NULL,
    sort_index               int NOT NULL DEFAULT 0,
    pinned                   boolean NOT NULL DEFAULT false,
    color                    text,
    icon                     text
);

-- Folders are derived from file paths (no folder table): keyed by dir, the
-- canonical spelling of `path_text`, as `train_folder` (0010).
CREATE TABLE workspace_folder (
    workspace_id uuid NOT NULL REFERENCES workspace (id) ON DELETE CASCADE,
    dir          text NOT NULL,
    PRIMARY KEY (workspace_id, dir)
);

-- A named collection brings its whole subtree through collection_closure.
CREATE TABLE workspace_collection (
    workspace_id  uuid NOT NULL REFERENCES workspace (id) ON DELETE CASCADE,
    collection_id uuid NOT NULL REFERENCES collection (id) ON DELETE CASCADE,
    PRIMARY KEY (workspace_id, collection_id)
);

CREATE INDEX workspace_collection_collection_idx ON workspace_collection (collection_id);
