-- classification: derived-cheap (indexes).
--
-- A keyword is found by its parent and name at every tagged registration, and
-- a search counts each matching keyword's photos through asset_keyword; both
-- tables had only their primary keys, which lead with other columns.
CREATE INDEX keyword_parent_name_idx ON keyword (parent_id, name);
CREATE INDEX asset_keyword_keyword_idx ON asset_keyword (keyword_id);
