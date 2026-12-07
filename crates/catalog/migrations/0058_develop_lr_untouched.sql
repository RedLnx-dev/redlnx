-- classification: authoritative (whether a saved develop is an edit).
--
-- An lrcat import stores Lightroom's settings for every photo, worked on or
-- not. `lr_untouched` marks the ones Lightroom never developed
-- (`hasDevelopAdjustmentsEx` not 1): they carry settings but are not edits.
-- Any later change of the adjustments, from any writer, makes them one.
ALTER TABLE develop ADD COLUMN lr_untouched boolean NOT NULL DEFAULT false;

CREATE FUNCTION develop_touched() RETURNS trigger AS $$
BEGIN
    IF NEW.adjustments IS DISTINCT FROM OLD.adjustments THEN
        NEW.lr_untouched := false;
    END IF;
    RETURN NEW;
END
$$ LANGUAGE plpgsql;

CREATE TRIGGER develop_touched BEFORE UPDATE ON develop
    FOR EACH ROW EXECUTE FUNCTION develop_touched();
