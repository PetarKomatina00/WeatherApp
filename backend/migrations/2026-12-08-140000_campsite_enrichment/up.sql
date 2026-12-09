-- Website evidence remains independent from OSM values and their lifecycle.
CREATE TABLE campsite_enrichments (
    campsite_id UUID NOT NULL REFERENCES campsites(id) ON DELETE CASCADE,
    provider TEXT NOT NULL CHECK (provider IN ('camp_dunav', 'belgrade_avala')),
    document JSONB NOT NULL CHECK (jsonb_typeof(document) = 'object'),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (campsite_id, provider)
);
