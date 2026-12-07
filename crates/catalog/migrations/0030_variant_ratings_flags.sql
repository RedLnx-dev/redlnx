-- Grading belongs to the row, not to the file: a virtual copy is a photo and
-- can be flagged, rated and coloured on its own. Kept beside ratings_flags
-- rather than inside it so the photo-level grading (XMP projection, import,
-- dedup, cull) stays exactly as it is; a variant with no row of its own simply
-- inherits the photo's.
CREATE TABLE variant_ratings_flags (
    variant_id uuid PRIMARY KEY REFERENCES variant (id) ON DELETE CASCADE,
    flags      int NOT NULL DEFAULT 0
);
CREATE INDEX variant_ratings_flags_flags_idx ON variant_ratings_flags (flags);
