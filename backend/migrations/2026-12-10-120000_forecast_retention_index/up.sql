-- The existing campsite/fetched_at index cannot efficiently scan all old snapshots.
CREATE INDEX campsite_forecast_retention_idx ON campsite_forecast_snapshots(fetched_at);
