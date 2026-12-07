-- classification: canonical-on-file (the workspace file carries `source_id`).
-- The imported lrcat catalog a workspace was made from, so asking again
-- opens the same workspace. No foreign key, as style_id and recipe_id: the
-- source may not exist on another machine, and an id that resolves to nothing
-- is ignored where it is used.
ALTER TABLE workspace ADD COLUMN source_id uuid;
