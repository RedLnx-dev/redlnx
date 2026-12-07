-- The face the user chose to show a person by; the lists fall back to the
-- best face in scope when it is unset, gone or outside the scope.
ALTER TABLE person
    ADD COLUMN cover_detection_id uuid REFERENCES face_detection (id) ON DELETE SET NULL;
