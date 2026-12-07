ALTER TABLE semantic
    ADD COLUMN IF NOT EXISTS auto_crop jsonb,
    ADD COLUMN IF NOT EXISTS auto_crop_model_hash text,
    ADD COLUMN IF NOT EXISTS auto_crop_computed_at timestamptz;
