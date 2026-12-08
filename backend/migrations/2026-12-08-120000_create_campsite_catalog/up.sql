CREATE TABLE campsites (
 id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
 name TEXT NOT NULL CHECK (length(trim(name)) > 0),
 city TEXT, region TEXT,
 latitude DOUBLE PRECISION NOT NULL CHECK (latitude BETWEEN -90 AND 90),
 longitude DOUBLE PRECISION NOT NULL CHECK (longitude BETWEEN -180 AND 180),
 description TEXT, website TEXT,
 created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
 updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE TABLE campsite_sources (
 id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
 campsite_id UUID NOT NULL REFERENCES campsites(id),
 source TEXT NOT NULL, external_id TEXT NOT NULL, source_url TEXT NOT NULL,
 field_provenance JSONB NOT NULL DEFAULT '{}',
 checked_at TIMESTAMPTZ NOT NULL DEFAULT now(),
 UNIQUE(source, external_id)
);
CREATE INDEX campsite_sources_campsite_idx ON campsite_sources(campsite_id);
CREATE TABLE campsite_amenities (
 campsite_id UUID PRIMARY KEY REFERENCES campsites(id),
 has_toilet BOOLEAN, has_shower BOOLEAN, has_parking BOOLEAN,
 has_electricity BOOLEAN, has_wifi BOOLEAN, has_refrigerator BOOLEAN,
 has_drinking_water BOOLEAN, is_pet_friendly BOOLEAN
);
CREATE TABLE campsite_rentals (
 id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
 campsite_id UUID NOT NULL REFERENCES campsites(id),
 equipment_type TEXT NOT NULL, available BOOLEAN, description TEXT,
 source_id UUID NOT NULL REFERENCES campsite_sources(id),
 UNIQUE(campsite_id, equipment_type)
);
CREATE TABLE campsite_contacts (
 id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
 campsite_id UUID NOT NULL REFERENCES campsites(id),
 contact_type TEXT NOT NULL CHECK (contact_type IN ('email','phone')),
 value TEXT NOT NULL CHECK (length(trim(value)) > 0), label TEXT,
 source_id UUID NOT NULL REFERENCES campsite_sources(id),
 UNIQUE(campsite_id, contact_type, value)
);
CREATE TABLE campsite_prices (
 id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
 campsite_id UUID NOT NULL REFERENCES campsites(id),
 description TEXT NOT NULL CHECK (length(trim(description)) > 0),
 amount NUMERIC CHECK (amount >= 0), currency TEXT, charging_unit TEXT,
 valid_from DATE, valid_until DATE,
 source_id UUID NOT NULL REFERENCES campsite_sources(id),
 CHECK (valid_until IS NULL OR valid_from IS NULL OR valid_until >= valid_from)
);
CREATE INDEX campsite_prices_campsite_idx ON campsite_prices(campsite_id);
