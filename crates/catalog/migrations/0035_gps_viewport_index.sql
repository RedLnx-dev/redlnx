-- Small map viewports filter native coordinates before longitude wrapping.
-- This adds one bounded-key index; no spatial extension is required.
CREATE INDEX gps_lat_lon_idx ON gps (lat, lon);
