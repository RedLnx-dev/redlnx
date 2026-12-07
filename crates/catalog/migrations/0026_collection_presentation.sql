-- classification: canonical-on-file (manual order, pin, colour and icon travel
-- in the .redlnxcollection; these columns are the hot index the sidebar reads.)
-- sort_index 0 on every existing row: ordering by (sort_index, name) equals the
-- name order until the photographer drags a row, so a populated catalog does
-- not jump on first launch.
-- color and icon hold slugs of the UI's fixed sets, never style values: an
-- unknown slug renders as "no choice" and never reaches CSS.
ALTER TABLE collection
    ADD COLUMN sort_index integer NOT NULL DEFAULT 0,
    ADD COLUMN pinned boolean NOT NULL DEFAULT false,
    ADD COLUMN color text,
    ADD COLUMN icon text;
