CREATE TABLE photo_state (
    profile text NOT NULL,
    content_fingerprint text NOT NULL,
    asset_id uuid REFERENCES asset(id) ON DELETE SET NULL,
    raw_path_hint text NOT NULL,
    feature_schema_id text NOT NULL,
    state_u16 bytea NOT NULL,
    state_missing bytea NOT NULL,
    PRIMARY KEY (profile, content_fingerprint)
);

CREATE TABLE edit_evidence (
    profile text NOT NULL,
    content_fingerprint text NOT NULL,
    variant_key text NOT NULL,
    edit_revision_hash text NOT NULL,
    asset_id uuid REFERENCES asset(id) ON DELETE SET NULL,
    variant_id uuid REFERENCES variant(id) ON DELETE SET NULL,
    edit_schema_id text NOT NULL,
    target_u16 bytea NOT NULL,
    provenance jsonb NOT NULL,
    effective_weight real NOT NULL,
    reason_bits bigint NOT NULL,
    mode_id text,
    user_verdict text,
    valid_from bigint NOT NULL,
    superseded_by text,
    record_payload bytea NOT NULL,
    PRIMARY KEY (profile, content_fingerprint, variant_key, edit_revision_hash)
);

CREATE UNIQUE INDEX edit_evidence_one_active_idx
ON edit_evidence (profile, content_fingerprint, variant_key)
WHERE superseded_by IS NULL;

CREATE INDEX edit_evidence_mode_weight_idx
ON edit_evidence (profile, mode_id, effective_weight DESC)
WHERE superseded_by IS NULL AND effective_weight > 0;

CREATE INDEX edit_evidence_verdict_active_idx
ON edit_evidence (profile, user_verdict)
WHERE superseded_by IS NULL;
