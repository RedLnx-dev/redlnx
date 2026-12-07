-- classification: derived-machine (where the catalog folder was when the store
-- was last opened). One row. A different folder at the next open is a catalog
-- that moved: the paths that moved with it follow (`catalog_root.rs`). Losing
-- the row costs one open that records the folder again and rewrites nothing.
CREATE TABLE catalog_root (
    only_row boolean PRIMARY KEY DEFAULT true CHECK (only_row),
    root     text NOT NULL
);
