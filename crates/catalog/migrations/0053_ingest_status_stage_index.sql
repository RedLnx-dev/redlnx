-- classification: derived-cheap (an index).
--
-- Every queue reads ingest_status by stage: the next batch of a pass, its
-- counts, its failures. The primary key leads with asset_id, so each of those
-- reads walked the whole table (all stages of all photos); on 285k photos the
-- next embedding batch took 2.8 s near the end of its queue.
CREATE INDEX ingest_status_stage_asset_idx ON ingest_status (stage, asset_id);
