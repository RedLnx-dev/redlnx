-- The recognizer whose vectors last grouped the people: a pass of another
-- recognizer over the whole catalog groups them again from scratch.
CREATE TABLE face_grouping_model (
    one      boolean PRIMARY KEY DEFAULT true CHECK (one),
    model_id text NOT NULL
);
