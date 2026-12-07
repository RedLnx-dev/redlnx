-- classification: canonical-on-file (a smart collection is a collection whose
-- members are a saved query IR, decisions/library-workspaces-and-collections:
-- the .redlnxcollection already carried both kinds). One table means rename,
-- nesting, closure, cover, presentation, rebuild and backup apply to both.
-- A smart row never has collection_member rows nor children.
ALTER TABLE collection
    ADD COLUMN kind text NOT NULL DEFAULT 'manual' CHECK (kind IN ('manual', 'smart')),
    ADD COLUMN query jsonb,
    ADD CONSTRAINT collection_smart_query CHECK ((kind = 'smart') = (query IS NOT NULL));

INSERT INTO collection (id, parent_id, name, origin, kind, query)
SELECT id, NULL, name, 'native', 'smart', ir FROM smart_collection;

INSERT INTO collection_closure (ancestor, descendant, depth)
SELECT id, id, 0 FROM smart_collection;

DROP TABLE smart_collection;
