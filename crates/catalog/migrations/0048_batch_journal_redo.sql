-- classification: canonical-on-catalog (the photographer's "redo" verdict on a
-- style's prediction: catalog metadata, it never touches an XMP or a user file).
--
-- A photo marked "redo" carries the mark on the journal row of the prediction
-- it rejects, so the style that made it, and what it predicted, travel with
-- the mark. Any later apply on the photo clears it. The partial index keeps
-- the per-style counts and the library filter off the whole journal.
ALTER TABLE batch_apply_journal ADD COLUMN redo_at text;
CREATE INDEX batch_apply_journal_redo_idx ON batch_apply_journal (pack_id)
    WHERE redo_at IS NOT NULL;
