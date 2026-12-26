// SPDX-License-Identifier: MIT
//! Web Mercator / OpenStreetMap slippy-tile math, geodesic distance, and
//! offline bounding-box tile enumeration.

use std::f64::consts::PI;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const MIN_ZOOM: u8 = 2;
pub const MAX_ZOOM: u8 = 18;
pub const DEFAULT_ZOOM: u8 = 13;
pub const TILE_SIZE_PX: f64 = 256.0;
pub const MIN_LAT: f64 = -85.051_128_78;
pub const MAX_LAT: f64 = 85.051_128_78;
pub const EARTH_RADIUS_KM: f64 = 6_371.008_8;
/// Rough average size of a compressed 256x256 OpenStreetMap PNG tile.
pub const ESTIMATED_TILE_BYTES: u64 = 18_000;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Coord {
    pub lat: f64,
    pub lon: f64,
}

impl Coord {
    pub const fn new(lat: f64, lon: f64) -> Self {
        Self { lat, lon }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TileCoord {
    pub z: u8,
    pub x: u32,
    pub y: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BoundingBox {
    pub min_lat: f64,
    pub max_lat: f64,
    pub min_lon: f64,
    pub max_lon: f64,
}

impl BoundingBox {
    pub fn normalized(lat_a: f64, lat_b: f64, lon_a: f64, lon_b: f64) -> Self {
        let a_lat = clamp_lat(lat_a);
        let b_lat = clamp_lat(lat_b);
        let a_lon = normalize_lon(lon_a);
        let b_lon = normalize_lon(lon_b);
        Self {
            min_lat: a_lat.min(b_lat),
            max_lat: a_lat.max(b_lat),
            min_lon: a_lon.min(b_lon),
            max_lon: a_lon.max(b_lon),
        }
    }
}

pub fn clamp_zoom(zoom: u8) -> u8 {
    zoom.clamp(MIN_ZOOM, MAX_ZOOM)
}

pub fn clamp_lat(lat: f64) -> f64 {
    if !lat.is_finite() {
        return 0.0;
    }
    lat.clamp(MIN_LAT, MAX_LAT)
}

pub fn normalize_lon(lon: f64) -> f64 {
    if !lon.is_finite() {
        return 0.0;
    }
    let mut wrapped = (lon + 180.0).rem_euclid(360.0) - 180.0;
    if wrapped == -180.0 && lon > 0.0 {
        wrapped = 180.0;
    }
    wrapped
}

/// Fractional OSM slippy-tile coordinates `(x, y)` at `zoom`.
pub fn lat_lon_to_frac_tile(lat: f64, lon: f64, zoom: u8) -> (f64, f64) {
    let z = clamp_zoom(zoom);
    let n = (1u64 << z) as f64;
    let lat_rad = clamp_lat(lat).to_radians();
    let lon_norm = normalize_lon(lon);
    let x = (lon_norm + 180.0) / 360.0 * n;
    let y = (1.0 - (lat_rad.tan() + 1.0 / lat_rad.cos()).ln() / PI) * 0.5 * n;
    (x, y)
}

/// Converts WGS84 `(lat, lon)` to integer OpenStreetMap slippy tile coordinates,
/// clamping zoom to `2..=18`.
pub fn lat_lon_to_tile(lat: f64, lon: f64, zoom: u8) -> TileCoord {
    let z = clamp_zoom(zoom);
    let max_idx = (1u32 << z) - 1;
    let (fx, fy) = lat_lon_to_frac_tile(lat, lon, z);
    let x = (fx.floor() as i64).clamp(0, max_idx as i64) as u32;
    let y = (fy.floor() as i64).clamp(0, max_idx as i64) as u32;
    TileCoord { z, x, y }
}

/// Converts an OpenStreetMap slippy tile's north-west corner `(x, y, zoom)`
/// back to WGS84 `(lat, lon)`.
pub fn tile_to_lat_lon(x: u32, y: u32, zoom: u8) -> Coord {
    let z = clamp_zoom(zoom);
    let n = (1u64 << z) as f64;
    let lon = (x as f64) / n * 360.0 - 180.0;
    let lat_rad = (PI * (1.0 - 2.0 * (y as f64) / n)).sinh().atan();
    Coord::new(lat_rad.to_degrees(), lon)
}

/// Converts fractional slippy-tile coordinates back to WGS84 `(lat, lon)`.
pub fn frac_tile_to_lat_lon(fx: f64, fy: f64, zoom: u8) -> Coord {
    let z = clamp_zoom(zoom);
    let n = (1u64 << z) as f64;
    let lon = normalize_lon(fx / n * 360.0 - 180.0);
    let clamped_y = fy.clamp(0.0, n);
    let lat_rad = (PI * (1.0 - 2.0 * clamped_y / n)).sinh().atan();
    Coord::new(clamp_lat(lat_rad.to_degrees()), lon)
}

/// Projects `target` into normalized viewport coordinates `(x_norm, y_norm)`
/// where `(0.5, 0.5)` is the center of a canvas of size `width_px x height_px`.
pub fn project_normalized(
    target: Coord,
    center: Coord,
    zoom: u8,
    width_px: f64,
    height_px: f64,
) -> (f32, f32) {
    let (cx, cy) = lat_lon_to_frac_tile(center.lat, center.lon, zoom);
    let (tx, ty) = lat_lon_to_frac_tile(target.lat, target.lon, zoom);
    let dx_px = (tx - cx) * TILE_SIZE_PX;
    let dy_px = (ty - cy) * TILE_SIZE_PX;
    let w = width_px.max(1.0);
    let h = height_px.max(1.0);
    ((0.5 + dx_px / w) as f32, (0.5 + dy_px / h) as f32)
}

/// Great-circle distance in kilometres using the haversine formula.
pub fn haversine_km(a: Coord, b: Coord) -> f64 {
    let d_lat = (b.lat - a.lat).to_radians();
    let d_lon = (b.lon - a.lon).to_radians();
    let lat1 = a.lat.to_radians();
    let lat2 = b.lat.to_radians();
    let h = (d_lat * 0.5).sin().powi(2) + lat1.cos() * lat2.cos() * (d_lon * 0.5).sin().powi(2);
    2.0 * EARTH_RADIUS_KM * h.clamp(0.0, 1.0).sqrt().asin()
}

/// Formats a distance in kilometres as clean metric text (`350 m`, `4.2 km`, `125 km`).
pub fn format_distance_km(km: f64) -> String {
    let km = km.max(0.0);
    if km < 1.0 {
        let meters = ((km * 1000.0) / 10.0).round() * 10.0;
        let meters = if meters < 10.0 && km > 0.0 {
            (km * 1000.0).round().max(1.0)
        } else {
            meters
        };
        if meters >= 1000.0 {
            "1.0 km".to_string()
        } else {
            format!("{} m", meters as u64)
        }
    } else if km < 100.0 {
        format!("{km:.1} km")
    } else {
        format!("{} km", km.round() as u64)
    }
}

/// Formats a duration in seconds as `1 min`, `24 min`, or `1 h 15 min`.
pub fn format_duration_secs(secs: f64) -> String {
    let total_mins = (secs.max(0.0) / 60.0).round() as u64;
    if total_mins <= 1 {
        "1 min".to_string()
    } else if total_mins < 60 {
        format!("{total_mins} min")
    } else {
        let h = total_mins / 60;
        let m = total_mins % 60;
        if m == 0 {
            format!("{h} h")
        } else {
            format!("{h} h {m} min")
        }
    }
}

/// Formats coordinates cleanly, e.g. `38.7223° N, 9.1393° W`.
pub fn format_coords(c: Coord) -> String {
    let ns = if c.lat >= 0.0 { 'N' } else { 'S' };
    let ew = if c.lon >= 0.0 { 'E' } else { 'W' };
    format!("{:.4}° {ns}, {:.4}° {ew}", c.lat.abs(), c.lon.abs())
}

/// Ground distance represented by `bar_px` pixels at `(lat, zoom)`.
pub fn scale_bar_label(lat: f64, zoom: u8, bar_px: f64) -> String {
    let z = clamp_zoom(zoom);
    let meters_per_px = 156_543.033_92 * clamp_lat(lat).to_radians().cos() / (1u64 << z) as f64;
    let km = (meters_per_px * bar_px.max(1.0)) / 1000.0;
    format_distance_km(km)
}

/// Computes the geographic bounding box visible in a viewport of `width_px x height_px`.
pub fn viewport_bbox(center: Coord, zoom: u8, width_px: f64, height_px: f64) -> BoundingBox {
    let z = clamp_zoom(zoom);
    let (cx, cy) = lat_lon_to_frac_tile(center.lat, center.lon, z);
    let half_w = (width_px.max(64.0) * 0.5) / TILE_SIZE_PX;
    let half_h = (height_px.max(64.0) * 0.5) / TILE_SIZE_PX;
    let nw = frac_tile_to_lat_lon(cx - half_w, cy - half_h, z);
    let se = frac_tile_to_lat_lon(cx + half_w, cy + half_h, z);
    BoundingBox::normalized(se.lat, nw.lat, nw.lon, se.lon)
}

/// Counts total tiles covering `bbox` across `min_zoom..=max_zoom`.
pub fn count_tiles_in_bbox(bbox: BoundingBox, min_zoom: u8, max_zoom: u8) -> u64 {
    let z0 = clamp_zoom(min_zoom);
    let z1 = clamp_zoom(max_zoom).max(z0);
    let mut total = 0u64;
    for z in z0..=z1 {
        let nw = lat_lon_to_tile(bbox.max_lat, bbox.min_lon, z);
        let se = lat_lon_to_tile(bbox.min_lat, bbox.max_lon, z);
        let dx = se.x.saturating_sub(nw.x) as u64 + 1;
        let dy = se.y.saturating_sub(nw.y) as u64 + 1;
        total = total.saturating_add(dx.saturating_mul(dy));
    }
    total
}

/// Enumerates OSM tiles covering `bbox` across `min_zoom..=max_zoom`, capped at `max_tiles`.
pub fn enumerate_tiles(
    bbox: BoundingBox,
    min_zoom: u8,
    max_zoom: u8,
    max_tiles: usize,
) -> Vec<TileCoord> {
    let z0 = clamp_zoom(min_zoom);
    let z1 = clamp_zoom(max_zoom).max(z0);
    let mut tiles = Vec::new();
    for z in z0..=z1 {
        let nw = lat_lon_to_tile(bbox.max_lat, bbox.min_lon, z);
        let se = lat_lon_to_tile(bbox.min_lat, bbox.max_lon, z);
        for x in nw.x..=se.x {
            for y in nw.y..=se.y {
                if tiles.len() >= max_tiles {
                    return tiles;
                }
                tiles.push(TileCoord { z, x, y });
            }
        }
    }
    tiles
}

pub fn estimate_cache_bytes(tile_count: u64) -> u64 {
    tile_count.saturating_mul(ESTIMATED_TILE_BYTES)
}

/// Path for a cached PNG tile: `<tiles_dir>/{z}/{x}/{y}.png`.
pub fn tile_cache_path(tiles_dir: &Path, tile: TileCoord) -> PathBuf {
    tiles_dir
        .join(tile.z.to_string())
        .join(tile.x.to_string())
        .join(format!("{}.png", tile.y))
}

/// Standard OpenStreetMap raster tile URL.
pub fn osm_tile_url(tile: TileCoord) -> String {
    format!(
        "https://tile.openstreetmap.org/{}/{}/{}.png",
        tile.z, tile.x, tile.y
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slippy_tile_roundtrip_and_zoom_clamping() {
        // Lisbon at zoom 13 -> known OSM tile (3888, 3138)
        let tile = lat_lon_to_tile(38.7223, -9.1393, 13);
        assert_eq!(tile, TileCoord { z: 13, x: 3888, y: 3138 });

        let nw = tile_to_lat_lon(tile.x, tile.y, tile.z);
        let se = tile_to_lat_lon(tile.x + 1, tile.y + 1, tile.z);
        assert!(nw.lat >= 38.7223 && se.lat <= 38.7223);
        assert!(nw.lon <= -9.1393 && se.lon >= -9.1393);

        // Zoom clamping to 2..=18
        assert_eq!(lat_lon_to_tile(0.0, 0.0, 0).z, MIN_ZOOM);
        assert_eq!(lat_lon_to_tile(0.0, 0.0, 25).z, MAX_ZOOM);
    }

    #[test]
    fn haversine_and_metric_formatting() {
        let lisbon = Coord::new(38.7223, -9.1393);
        let porto = Coord::new(41.1579, -8.6291);
        let km = haversine_km(lisbon, porto);
        assert!((km - 274.2).abs() < 2.0, "expected ~274 km, got {km}");
        assert_eq!(haversine_km(lisbon, lisbon), 0.0);

        assert_eq!(format_distance_km(0.35), "350 m");
        assert_eq!(format_distance_km(4.24), "4.2 km");
        assert_eq!(format_distance_km(274.2), "274 km");
        assert_eq!(format_duration_secs(45.0), "1 min");
        assert_eq!(format_duration_secs(1800.0), "30 min");
        assert_eq!(format_duration_secs(5100.0), "1 h 25 min");
    }

    #[test]
    fn bbox_tile_enumeration_and_paths() {
        let bbox = BoundingBox::normalized(38.70, 38.74, -9.16, -9.12);
        let count = count_tiles_in_bbox(bbox, 13, 14);
        let tiles = enumerate_tiles(bbox, 13, 14, 100);
        assert_eq!(tiles.len() as u64, count);
        assert!(count >= 4);
        assert_eq!(estimate_cache_bytes(count), count * ESTIMATED_TILE_BYTES);

        let capped = enumerate_tiles(bbox, 13, 15, 3);
        assert_eq!(capped.len(), 3);

        let p = tile_cache_path(Path::new("/tmp/tiles"), TileCoord { z: 13, x: 3888, y: 3138 });
        assert_eq!(p, PathBuf::from("/tmp/tiles/13/3888/3138.png"));
        assert_eq!(
            osm_tile_url(TileCoord { z: 13, x: 3888, y: 3138 }),
            "https://tile.openstreetmap.org/13/3888/3138.png"
        );
    }
}
