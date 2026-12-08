-- Intentionally fail rather than discard unnamed records during rollback.
ALTER TABLE campsites ALTER COLUMN name SET NOT NULL;
ALTER TABLE campsite_sources DROP COLUMN raw_element;
