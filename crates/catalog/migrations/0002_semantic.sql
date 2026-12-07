-- Semantic spine: CLIP two-tower default is ViT-B-16-SigLIP-i18n-256 (embed_dim
-- 768, verified upstream). The embedding table is empty pre-population, so the
-- retype is a catalog-only ALTER.
ALTER TABLE embedding ALTER COLUMN embedding TYPE vector(768);

-- Kind v1: video/other are display-only classes (semantic/ML stages skip
-- kind NOT IN ('raw','dng','jpeg')). Real catalogs carry VIDEO/PNG/TIFF/PSD
-- rows that previously fell back to 'raw'.
ALTER TABLE file DROP CONSTRAINT file_kind_check;
ALTER TABLE file ADD CONSTRAINT file_kind_check
    CHECK (kind IN ('raw', 'dng', 'xmp', 'jpeg', 'video', 'other'));
