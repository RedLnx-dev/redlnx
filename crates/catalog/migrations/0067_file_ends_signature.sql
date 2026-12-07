-- The end signature of a photo file: BLAKE3-256 over its length and its first
-- and last 64 KiB (`redlnx_core::content_identity::ends_signature`). An import
-- looks an incoming photo up by it without reading the photo whole; identity
-- stays `content_fingerprint`.
ALTER TABLE file ADD COLUMN ends_signature bytea;
CREATE INDEX file_ends_signature_idx ON file (ends_signature) WHERE ends_signature IS NOT NULL;

-- A signature describes the content the row last saw: a new content
-- fingerprint, size or mtime voids it, whichever statement wrote them.
CREATE FUNCTION file_ends_signature_void() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.ends_signature IS NOT DISTINCT FROM OLD.ends_signature
       AND ((OLD.content_fingerprint IS NOT NULL
             AND NEW.content_fingerprint IS DISTINCT FROM OLD.content_fingerprint)
            OR NEW.bytes IS DISTINCT FROM OLD.bytes
            OR NEW.mtime IS DISTINCT FROM OLD.mtime) THEN
        NEW.ends_signature := NULL;
    END IF;
    RETURN NEW;
END $$;

CREATE TRIGGER file_ends_signature_void BEFORE UPDATE OF content_fingerprint, bytes, mtime ON file
    FOR EACH ROW EXECUTE FUNCTION file_ends_signature_void();
