-- classification: derived-cheap (person_summary, person_summary_state: the
-- whole catalog's people as last counted; listing them counts them again).
--
-- Counting every person's photos, events and best face reads every face of
-- the catalog. The count is kept, and counted again only after something it
-- reads has changed.
CREATE TABLE person_summary (
    person_id    uuid PRIMARY KEY REFERENCES person (id) ON DELETE CASCADE,
    photos       bigint NOT NULL,
    events       bigint NOT NULL,
    detection_id uuid NOT NULL,
    asset_id     uuid NOT NULL,
    bbox_norm    real[] NOT NULL
);

-- One row. status: stale (count again), counting (a count runs), fresh (the
-- summary stands for model_id's vectors).
CREATE TABLE person_summary_state (
    one      boolean PRIMARY KEY DEFAULT true CHECK (one),
    status   text NOT NULL DEFAULT 'stale' CHECK (status IN ('stale', 'counting', 'fresh')),
    model_id text
);
INSERT INTO person_summary_state DEFAULT VALUES;

-- A statement that is already stale touches no row and takes no lock.
CREATE FUNCTION person_summary_touch() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE person_summary_state SET status = 'stale' WHERE status <> 'stale';
    RETURN NULL;
END
$$;

CREATE TRIGGER person_summary_touch AFTER INSERT OR UPDATE OR DELETE ON face_assignment
    FOR EACH STATEMENT EXECUTE FUNCTION person_summary_touch();
CREATE TRIGGER person_summary_touch AFTER UPDATE OR DELETE ON face_detection
    FOR EACH STATEMENT EXECUTE FUNCTION person_summary_touch();

-- A photo's capture time, folder and content are counted only where it has
-- faces: an import or a fingerprint pass over photos without any leaves the
-- count standing. A photo without faces that joins or splits two events moves
-- a person's events at the next count. A removed photo takes its detections
-- with it, which the trigger above hears.
CREATE FUNCTION person_summary_touch_photo() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    photo uuid;
BEGIN
    IF TG_TABLE_NAME = 'asset' THEN
        photo := NEW.id;
    ELSE
        photo := NEW.asset_id;
    END IF;
    UPDATE person_summary_state SET status = 'stale'
    WHERE status <> 'stale'
      AND EXISTS (SELECT 1 FROM face_detection d WHERE d.asset_id = photo);
    RETURN NULL;
END
$$;

CREATE TRIGGER person_summary_touch AFTER UPDATE OF capture_ts, primary_file_id ON asset
    FOR EACH ROW
    WHEN (OLD.capture_ts IS DISTINCT FROM NEW.capture_ts
          OR OLD.primary_file_id IS DISTINCT FROM NEW.primary_file_id)
    EXECUTE FUNCTION person_summary_touch_photo();
CREATE TRIGGER person_summary_touch AFTER UPDATE OF path, kind, content_fingerprint ON file
    FOR EACH ROW
    WHEN (OLD.path IS DISTINCT FROM NEW.path OR OLD.kind IS DISTINCT FROM NEW.kind
          OR OLD.content_fingerprint IS DISTINCT FROM NEW.content_fingerprint)
    EXECUTE FUNCTION person_summary_touch_photo();
