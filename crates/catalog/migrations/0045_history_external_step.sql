-- classification: canonical-on-file (the history steps live in the photo's
-- .redlnx sidecar; this is their projection). An XMP changed elsewhere after a
-- RedLnx save enters the history as an "external" step.
ALTER TABLE develop_history_step DROP CONSTRAINT develop_history_step_source_check;
ALTER TABLE develop_history_step ADD CONSTRAINT develop_history_step_source_check
    CHECK (source IN ('user', 'import-lr', 'bridge', 'external'));
