-- Preserve unnamed source objects without inventing display names.
ALTER TABLE campsites ALTER COLUMN name DROP NOT NULL;
-- Keep all original tags and coordinates, including fields not yet normalized.
ALTER TABLE campsite_sources ADD COLUMN raw_element JSONB;
