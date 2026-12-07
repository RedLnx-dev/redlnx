-- One row per photo of a burst the photographer saved from the Cull page: the
-- proposal the engine made beside what was kept, so within-burst preferences
-- can later be measured and learned. `final_rating`/`final_pick` against
-- `suggested_rating`/`engine_pick` tells an accepted proposal from a changed
-- one. No face identity, crop or embedding is stored.
CREATE TABLE IF NOT EXISTS cull_choice (
    id               bigserial PRIMARY KEY,
    session_id       uuid NOT NULL,
    recorded_at      timestamptz NOT NULL DEFAULT now(),
    burst            text NOT NULL,
    path             text NOT NULL,
    asset_id         uuid REFERENCES asset (id) ON DELETE SET NULL,
    suggested_rating smallint NOT NULL,
    final_rating     smallint NOT NULL,
    final_pick       smallint,
    engine_pick      boolean NOT NULL,
    quality_score    real NOT NULL,
    evidence_schema  int NOT NULL
);
CREATE INDEX IF NOT EXISTS cull_choice_session_idx ON cull_choice (session_id);
