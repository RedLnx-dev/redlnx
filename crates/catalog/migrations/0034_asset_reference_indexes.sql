-- Removing an asset cascades (or sets NULL) through every table that points at
-- it. A referencing column with no index of its own makes Postgres scan the
-- whole table for each deleted asset: one photo "Remove from catalog" took tens
-- of seconds. These columns were only covered as the second key of a primary
-- key, or not at all.
CREATE INDEX collection_member_asset_idx ON collection_member (asset_id);
CREATE INDEX stack_member_asset_idx ON stack_member (asset_id);
CREATE INDEX stack_pick_asset_idx ON stack (pick_asset_id);
CREATE INDEX photo_state_asset_idx ON photo_state (asset_id);
CREATE INDEX edit_evidence_asset_idx ON edit_evidence (asset_id);
CREATE INDEX edit_evidence_variant_idx ON edit_evidence (variant_id);
CREATE INDEX develop_history_step_asset_idx ON develop_history_step (asset_id);
CREATE INDEX cull_choice_asset_idx ON cull_choice (asset_id);
CREATE INDEX catalog_asset_source_variant_idx ON catalog_asset_source (variant_id);
