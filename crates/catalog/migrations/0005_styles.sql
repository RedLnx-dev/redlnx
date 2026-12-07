-- classification: canonical-on-file (style index; the style directory and
-- style.json are the truth, this row is rebuildable by rescan)
CREATE TABLE style (
    id           uuid PRIMARY KEY,
    slug         text NOT NULL UNIQUE,
    name         text NOT NULL,
    kind         text NOT NULL CHECK (kind IN ('extracted', 'authored', 'pack', 'lr_preset', 'dtstyle', 'costyle')),
    provenance   jsonb NOT NULL,
    license      text,
    version      int NOT NULL DEFAULT 1,
    content_hash text NOT NULL UNIQUE,
    path         text NOT NULL,
    created_ts   timestamptz NOT NULL DEFAULT now(),
    updated_ts   timestamptz NOT NULL DEFAULT now()
);

-- classification: derived-costly (matching embeddings; expensive to rebuild,
-- versioned by model_id and scope)
CREATE TABLE style_embedding (
    style_id  uuid NOT NULL REFERENCES style (id) ON DELETE CASCADE,
    model_id  text NOT NULL,
    scope     text NOT NULL,
    embedding vector(768),
    PRIMARY KEY (style_id, model_id, scope)
);

-- usage provenance: which style produced a develop variant.
ALTER TABLE develop ADD COLUMN style_id uuid REFERENCES style (id);
