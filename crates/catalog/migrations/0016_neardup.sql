-- classification: derived-cheap (near-duplicate candidate pairs at the baked
-- conservative threshold, computed offline by the resumable neardup sweep
-- over the HNSW index; rebuildable from embeddings at any time. Review-only:
-- nothing acts on these rows automatically)
CREATE TABLE near_dup_pair (
    asset_a  uuid NOT NULL REFERENCES asset (id) ON DELETE CASCADE,
    asset_b  uuid NOT NULL REFERENCES asset (id) ON DELETE CASCADE,
    model_id text NOT NULL,
    distance real NOT NULL,
    PRIMARY KEY (asset_a, asset_b, model_id),
    CHECK (asset_a < asset_b)
);
CREATE INDEX near_dup_pair_b_idx ON near_dup_pair (asset_b);
