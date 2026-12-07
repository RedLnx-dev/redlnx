-- classification: canonical-on-file (export-recipe index; the .redlnxrecipe file
-- is the truth, this row is a rebuildable hot index, as for
-- style/collection; decision export-recipes-contract.md). Keyed by the
-- stable recipe id; names are not unique (collision policy is suffix).
CREATE TABLE export_recipe (
    id           uuid PRIMARY KEY,
    name         text NOT NULL,
    description  text NOT NULL DEFAULT '',
    content_hash text NOT NULL,
    target_count int NOT NULL DEFAULT 0,
    path         text NOT NULL,
    created_ts   timestamptz NOT NULL DEFAULT now(),
    updated_ts   timestamptz NOT NULL DEFAULT now()
);

-- List/pick ordering is by display name (the picker's natural order).
CREATE INDEX export_recipe_name_idx ON export_recipe (name);
