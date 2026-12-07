-- batch_apply_journal: per-photo undo safety
-- net for the apply-by-pack commit. Operational record, never canonical truth
-- (the canonical stays the current XMP): losing this table loses undo
-- history, not work.
--
-- One row per (batch, photo). The provenance columns are the same tuple the
-- commit stamps into the sidecar's `redlnx:AppliedBy*` block (one tuple,
-- two carriers). `status` implements the commit protocol:
--   'pending'   — snapshot journaled, sidecar write in flight;
--   'committed' — sidecar written, row finalized;
--   'aborted'   — crash before the sidecar write; canonical untouched.
-- A crash in any window is repaired by comparing the sidecar's
-- AppliedByBatchId against the pending rows (engine `resume_batch`).
CREATE TABLE batch_apply_journal (
    batch_id       text NOT NULL,
    asset_id       text NOT NULL,
    -- Where the sidecar was (or would have been) written; rollback restores here.
    xmp_path       text NOT NULL,
    -- Full pre-write sidecar bytes; NULL = no sidecar existed before this
    -- apply (rollback then removes the file). Byte-stream fidelity is the
    -- rollback oracle, hence bytea and not text.
    prior_xmp      bytea,
    -- Parsed prior develop state, best-effort (inspection/UI; the bytes above
    -- are what rollback writes).
    prior_state    jsonb,
    applied_state  jsonb NOT NULL,
    pack_id        text NOT NULL,
    pack_hash      text NOT NULL,
    model_id       text NOT NULL,
    seam_version   text NOT NULL,
    confidence     real NOT NULL,
    -- Commit wall-clock, RFC3339 — textually identical to the sidecar's
    -- AppliedByTs (the tuple must match across the two carriers).
    ts             text NOT NULL,
    status         text NOT NULL DEFAULT 'pending'
                   CHECK (status IN ('pending', 'committed', 'aborted')),
    -- Rollback never deletes history: the row stays, stamped.
    rolled_back_at text,
    PRIMARY KEY (batch_id, asset_id)
);

-- Rollback-conflict and per-photo history lookups go by asset.
CREATE INDEX batch_apply_journal_asset_idx ON batch_apply_journal (asset_id);
