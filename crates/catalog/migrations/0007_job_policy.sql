-- job_policy: per-stage consent + scheduling
-- for the background job engine. One row per stage key (same namespaces as
-- ingest_status: 'previews', 'fingerprint:blake3', 'embedding:<model_id>').
-- Absent row = the stage's built-in default (see catalog::job_policy).
CREATE TABLE job_policy (
    stage       text PRIMARY KEY,
    -- Consent: a disabled stage never starts, scheduled or manual.
    enabled     boolean NOT NULL DEFAULT true,
    -- 'manual' (button only) | 'idle' (starts when the app is idle).
    schedule    text NOT NULL DEFAULT 'manual',
    -- Optional throttle hint (items per minute); NULL = unthrottled.
    rate        integer,
    -- Optional folder-subtree scope; NULL = whole catalog.
    scope       text,
    -- Duty cycle percent (work X%, breathe 100-X%); NULL = always-on.
    duty_cycle  integer CHECK (duty_cycle IS NULL OR duty_cycle BETWEEN 1 AND 100)
);
