-- Smart collection = a saved query IR (decisions/library-semantic-search-stack.md §4):
-- the same jsonb object the search bar and the filter panel produce. Separate from
-- the imported lrcat `collection` tree on purpose (that one is import fidelity).
CREATE TABLE smart_collection (
    id         uuid PRIMARY KEY,
    name       text NOT NULL,
    ir         jsonb NOT NULL,
    created_ts timestamptz NOT NULL DEFAULT now()
);
