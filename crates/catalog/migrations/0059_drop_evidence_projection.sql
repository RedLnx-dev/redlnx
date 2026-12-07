-- classification: derived-cheap (drops a projection nothing reads).
--
-- The training evidence lives in the evidence archive beside the style
-- library; its catalog projection had no writer and no reader left.
DROP TABLE IF EXISTS edit_evidence;
DROP TABLE IF EXISTS photo_state;
