// RedLnx - 2026 - Read the manifesto : https://redlnx.dev
// Agpl3 - © Daniele Di Egidio
//
//
//                  ▄
//                  █   ▄
//                 █▀  ▄▀
//               ▄██▒▄▄█
//              ▄███▄▄███▄▄
//    ▒▒▒▒▒▒▒▒▒▄████████████      ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
//      ▒▒▒▒▒▒▀███████████▄██▄    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
//        ▒▒▒▒▄████████████████   ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
//           ▄████████████████    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
//          ▄███████████▀▀▀▀▀▀    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
//          ██████▀▒▒▀██▄         ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
//         ████▀▀▒▒▒▒▒▀██▄
//        ██▀▀       ▒▒▒███
//       ▀▀              ▀▀█
//
//    "The old world is dying, and the new world struggles to be born: now is the time of monsters."
//    A. Gramsci
//

//! On-demand geographic summaries over the same population as library search.

use sqlx::{FromRow, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::store::{
    PHOTO_KINDS_SQL, push_bucket_facet_joins, push_facet_conditions, push_stacked_exclusion,
};
use crate::{CatalogError, FacetFilter, Result, Store};

const MAX_MARKERS: usize = 2048;

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MapExtent {
    pub bounds: Option<[f64; 4]>,
    pub total: i64,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MapMarker {
    pub longitude: f64,
    pub latitude: f64,
    pub count: i64,
    pub photo_id: Option<Uuid>,
    /// The member nearest the cell centroid; the marker sits on it.
    pub cover_id: Uuid,
    pub bounds: [f64; 4],
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MapMarkers {
    pub markers: Vec<MapMarker>,
    pub total: i64,
    pub truncated: bool,
}

/// Photos per capture month inside an envelope, newest first; `unknown` last.
#[derive(Debug, Clone, FromRow, serde::Serialize)]
pub struct MapMonth {
    pub ym: String,
    pub count: i64,
}

#[derive(FromRow)]
struct ExtentRow {
    total: i64,
    south: Option<f64>,
    north: Option<f64>,
    west: Option<f64>,
    east: Option<f64>,
    shifted_west: Option<f64>,
    shifted_east: Option<f64>,
}

#[derive(FromRow)]
struct MarkerRow {
    longitude: f64,
    latitude: f64,
    count: i64,
    photo_id: Option<Uuid>,
    cover_id: Uuid,
    west: f64,
    east: f64,
    south: f64,
    north: f64,
    total: i64,
}

fn longitude(value: f64) -> f64 {
    (value + 180.0).rem_euclid(360.0) - 180.0
}

fn selected(facets: &FacetFilter, asset_ids: Option<&[Uuid]>) -> QueryBuilder<Postgres> {
    selected_in_viewport(facets, asset_ids, None)
}

fn selected_in_viewport(
    facets: &FacetFilter,
    asset_ids: Option<&[Uuid]>,
    viewport: Option<&Viewport>,
) -> QueryBuilder<Postgres> {
    let mut builder = QueryBuilder::new(
        "WITH selected AS (SELECT a.id, a.capture_ts, g.lat, CASE WHEN g.lon = 180 THEN -180 ELSE g.lon END AS lon FROM gps g JOIN asset a ON a.id = g.asset_id JOIN file f ON f.id = a.primary_file_id",
    );
    push_bucket_facet_joins(&mut builder, facets);
    builder.push(" WHERE f.kind IN ").push(PHOTO_KINDS_SQL);
    builder.push(" AND g.lat BETWEEN -90 AND 90 AND g.lon BETWEEN -180 AND 180");
    if let Some(viewport) = viewport {
        // Filter the stored coordinates before CASE normalization, so the
        // ordinary latitude/longitude index can prune a small viewport.
        builder
            .push(" AND g.lat BETWEEN ")
            .push_bind(viewport.south)
            .push(" AND ")
            .push_bind(viewport.north);
        if viewport.width < 360.0 {
            let east = viewport.west + viewport.width;
            builder.push(" AND (");
            if east <= 180.0 {
                builder
                    .push("g.lon BETWEEN ")
                    .push_bind(viewport.west)
                    .push(" AND ")
                    .push_bind(east);
                if viewport.west == -180.0 {
                    builder.push(" OR g.lon = 180");
                }
                if east == 180.0 {
                    builder.push(" OR g.lon = -180");
                }
            } else {
                builder
                    .push("g.lon >= ")
                    .push_bind(viewport.west)
                    .push(" OR g.lon <= ")
                    .push_bind(east - 360.0);
            }
            builder.push(")");
        }
    }
    push_facet_conditions(&mut builder, facets, "a.id");
    push_stacked_exclusion(&mut builder, facets, "a.id", asset_ids);
    if let Some(ids) = asset_ids {
        builder.push(" AND a.id = ANY(").push_bind(ids).push(")");
    }
    builder.push(") ");
    builder
}

struct Viewport {
    west: f64,
    south: f64,
    north: f64,
    width: f64,
}

impl Viewport {
    fn new([west, south, east, north]: [f64; 4]) -> Result<Self> {
        if [west, south, east, north]
            .iter()
            .any(|value| !value.is_finite())
            || !(-90.0..=90.0).contains(&south)
            || !(-90.0..=90.0).contains(&north)
            || south > north
            || west.abs() > 1e6
            || east.abs() > 1e6
        {
            return Err(CatalogError::Invalid("invalid map viewport".into()));
        }
        let width = if (east - west).abs() >= 360.0 {
            360.0
        } else {
            (east - west).rem_euclid(360.0).max(1e-9)
        };
        Ok(Self {
            west: longitude(west),
            south,
            north,
            width,
        })
    }

    /// Marker envelopes round-trip through `longitude`, which can move an edge
    /// past the photo it came from; a single-point envelope then matches nothing.
    fn padded(self) -> Self {
        const EPSILON: f64 = 1e-7;
        Self {
            west: longitude(self.west - EPSILON),
            south: (self.south - EPSILON).max(-90.0),
            north: (self.north + EPSILON).min(90.0),
            width: (self.width + 2.0 * EPSILON).min(360.0),
        }
    }
}

fn visible(
    facets: &FacetFilter,
    asset_ids: Option<&[Uuid]>,
    viewport: &Viewport,
) -> QueryBuilder<Postgres> {
    let mut query = selected_in_viewport(facets, asset_ids, Some(viewport));
    query
        .push(", viewport AS (SELECT id, capture_ts, lat, lon, CASE WHEN lon < ")
        .push_bind(viewport.west)
        .push(" THEN lon + 360 ELSE lon END AS x FROM selected WHERE lat BETWEEN ")
        .push_bind(viewport.south)
        .push(" AND ")
        .push_bind(viewport.north)
        .push("), visible AS (SELECT * FROM viewport WHERE x BETWEEN ")
        .push_bind(viewport.west)
        .push(" AND ")
        .push_bind(viewport.west + viewport.width)
        .push(") ");
    query
}

impl Store {
    pub async fn map_extent(
        &self,
        facets: &FacetFilter,
        asset_ids: Option<&[Uuid]>,
    ) -> Result<MapExtent> {
        let mut query = selected(facets, asset_ids);
        query.push("SELECT COUNT(*) AS total, MIN(lat) AS south, MAX(lat) AS north, MIN(lon) AS west, MAX(lon) AS east, MIN(CASE WHEN lon < 0 THEN lon + 360 ELSE lon END) AS shifted_west, MAX(CASE WHEN lon < 0 THEN lon + 360 ELSE lon END) AS shifted_east FROM selected");
        let row: ExtentRow = query.build_query_as().fetch_one(&self.pool).await?;
        let bounds = row.west.zip(row.east).zip(row.south.zip(row.north)).map(
            |((west, east), (south, north))| {
                if let Some((shifted_west, shifted_east)) = row.shifted_west.zip(row.shifted_east)
                    && shifted_east - shifted_west < east - west
                {
                    [
                        longitude(shifted_west),
                        south,
                        longitude(shifted_east),
                        north,
                    ]
                } else {
                    [west, south, east, north]
                }
            },
        );
        Ok(MapExtent {
            bounds,
            total: row.total,
        })
    }

    /// Aggregate before transport. Zoom chooses approximately 64-pixel cells;
    /// viewport dimensions impose a lower cell-size bound, hence a hard marker
    /// ceiling even when the user zooms out over a million geotagged photos.
    pub async fn map_markers(
        &self,
        facets: &FacetFilter,
        asset_ids: Option<&[Uuid]>,
        bounds: [f64; 4],
        zoom: f64,
    ) -> Result<MapMarkers> {
        let viewport = Viewport::new(bounds)?;
        if !zoom.is_finite() {
            return Err(CatalogError::Invalid("invalid map zoom".into()));
        }
        let cell = 360.0 / (2.0_f64.powf(zoom.clamp(0.0, 24.0)) * 8.0);
        let lon_cell = cell.max(viewport.width / 48.0);
        let lat_cell = cell.max((viewport.north - viewport.south).max(1e-9) / 32.0);
        let mut query = visible(facets, asset_ids, &viewport);
        query.push(", binned AS (SELECT id, x, lat, floor((x - ").push_bind(viewport.west).push(") / ").push_bind(lon_cell)
            .push(") AS bx, floor((lat - ").push_bind(viewport.south).push(") / ").push_bind(lat_cell)
            .push(") AS by FROM visible), bins AS (SELECT bx, by, AVG(x) AS cx, AVG(lat) AS cy, COUNT(*) AS count, MIN(x) AS west, MAX(x) AS east, MIN(lat) AS south, MAX(lat) AS north FROM binned GROUP BY bx, by)")
            // A centroid can fall between two distant groups; the marker sits on a real photo.
            .push(", covers AS (SELECT DISTINCT ON (b.bx, b.by) b.bx, b.by, p.id, p.x, p.lat FROM bins b JOIN binned p ON p.bx = b.bx AND p.by = b.by ORDER BY b.bx, b.by, (p.x - b.cx) * (p.x - b.cx) + (p.lat - b.cy) * (p.lat - b.cy), p.id)")
            .push(" SELECT c.x AS longitude, c.lat AS latitude, b.count, CASE WHEN b.count = 1 THEN c.id END AS photo_id, c.id AS cover_id, b.west, b.east, b.south, b.north, SUM(b.count) OVER ()::bigint AS total FROM bins b JOIN covers c ON c.bx = b.bx AND c.by = b.by ORDER BY b.count DESC, b.bx, b.by LIMIT ").push_bind(MAX_MARKERS as i64 + 1);
        let mut rows: Vec<MarkerRow> = query.build_query_as().fetch_all(&self.pool).await?;
        let total = rows.first().map_or(0, |row| row.total);
        let truncated = rows.len() > MAX_MARKERS;
        rows.truncate(MAX_MARKERS);
        Ok(MapMarkers {
            total,
            truncated,
            markers: rows
                .into_iter()
                .map(|row| MapMarker {
                    longitude: longitude(row.longitude),
                    latitude: row.latitude,
                    count: row.count,
                    photo_id: row.photo_id,
                    cover_id: row.cover_id,
                    bounds: [
                        longitude(row.west),
                        row.south,
                        longitude(row.east),
                        row.north,
                    ],
                })
                .collect(),
        })
    }
    /// A bounded logical-photo page within a marker's geographic envelope.
    /// Count is independent of offset, so an empty last page retains the total.
    pub async fn map_member_ids(
        &self,
        facets: &FacetFilter,
        asset_ids: Option<&[Uuid]>,
        bounds: [f64; 4],
        offset: i64,
        limit: i64,
    ) -> Result<(i64, Vec<Uuid>)> {
        let viewport = Viewport::new(bounds)?.padded();
        let mut query = visible(facets, asset_ids, &viewport);
        query
            .push(
                ", page AS (SELECT id FROM visible ORDER BY capture_ts DESC NULLS LAST, id LIMIT ",
            )
            .push_bind(limit.clamp(1, 100))
            .push(" OFFSET ")
            .push_bind(offset.max(0))
            .push(") SELECT (SELECT COUNT(*) FROM visible), ARRAY(SELECT id FROM page)");
        Ok(query.build_query_as().fetch_one(&self.pool).await?)
    }

    /// The month histogram behind `map_member_ids`' ordering, for a time rail.
    pub async fn map_member_months(
        &self,
        facets: &FacetFilter,
        asset_ids: Option<&[Uuid]>,
        bounds: [f64; 4],
    ) -> Result<Vec<MapMonth>> {
        let viewport = Viewport::new(bounds)?.padded();
        let mut query = visible(facets, asset_ids, &viewport);
        query.push("SELECT ym, COUNT(*) AS count FROM (SELECT COALESCE(to_char(capture_ts AT TIME ZONE 'UTC', 'YYYY-MM'), 'unknown') AS ym FROM visible) months GROUP BY ym ORDER BY ym = 'unknown', ym DESC");
        Ok(query.build_query_as().fetch_all(&self.pool).await?)
    }
}
