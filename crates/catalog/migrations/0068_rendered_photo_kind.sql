-- TIFF, PNG, WebP, AVIF and JPEG XL are display-referred like a JPEG or a
-- HEIC and develop on the same path: the rows filed as 'other' or 'raw' join
-- the photo kinds.
UPDATE file SET kind = 'jpeg'
WHERE kind IN ('other', 'raw') AND lower(path) ~ '\.(tiff?|png|webp|avif|jxl)$';
