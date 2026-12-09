-- A retrieved forecast is evidence at a point in time, never a weather guarantee.
CREATE TABLE campsite_forecast_snapshots (
 id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
 campsite_id UUID NOT NULL REFERENCES campsites(id) ON DELETE CASCADE,
 fetched_at TIMESTAMPTZ NOT NULL,
 provider TEXT NOT NULL CHECK (provider = 'OpenWeather'),
 document JSONB NOT NULL CHECK (jsonb_typeof(document) = 'object')
);
CREATE INDEX campsite_forecast_recent_idx
 ON campsite_forecast_snapshots(campsite_id, fetched_at DESC);
