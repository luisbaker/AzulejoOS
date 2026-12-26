// SPDX-License-Identifier: MIT
//! Places, offline gazetteer, OpenStreetMap Nominatim & OSRM parsers,
//! saved favorites, offline tile cache metadata, and consent-first location.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use azulejo::{paths, phone::now_ms, Storage};
use serde::{Deserialize, Serialize};

use crate::geo::{
    clamp_lat, clamp_zoom, count_tiles_in_bbox, enumerate_tiles, estimate_cache_bytes,
    frac_tile_to_lat_lon, haversine_km, lat_lon_to_frac_tile, normalize_lon, osm_tile_url,
    tile_cache_path, viewport_bbox, BoundingBox, Coord, TileCoord, DEFAULT_ZOOM, MAX_ZOOM,
    MIN_ZOOM, TILE_SIZE_PX,
};

pub const APP_ID: &str = "azulejo.maps";
pub const USER_AGENT: &str = "AzulejoOS-Maps/0.3 (+https://github.com/luisbaker/AzulejoOS)";
pub const MAX_OFFLINE_TILES_PER_SAVE: usize = 64;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub id: String,
    pub name: String,
    pub category: String,
    pub country: String,
    pub lat: f64,
    pub lon: f64,
    #[serde(default)]
    pub saved: bool,
}

impl Place {
    pub fn coord(&self) -> Coord {
        Coord::new(self.lat, self.lon)
    }

    pub fn subtitle(&self) -> String {
        if self.country.is_empty() {
            self.category.clone()
        } else if self.category.is_empty() {
            self.country.clone()
        } else {
            format!("{} · {}", self.category, self.country)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TravelMode {
    Walk,
    Drive,
    Cycle,
}

impl TravelMode {
    pub fn from_index(index: i32) -> Self {
        match index {
            1 => Self::Drive,
            2 => Self::Cycle,
            _ => Self::Walk,
        }
    }

    pub fn to_index(self) -> i32 {
        match self {
            Self::Walk => 0,
            Self::Drive => 1,
            Self::Cycle => 2,
        }
    }

    pub fn osrm_profile(self) -> &'static str {
        match self {
            Self::Walk => "foot",
            Self::Drive => "driving",
            Self::Cycle => "cycling",
        }
    }

    /// Average fallback speed in km/h for offline straight-line estimates.
    pub fn fallback_kmh(self) -> f64 {
        match self {
            Self::Walk => 4.8,
            Self::Drive => 60.0,
            Self::Cycle => 16.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RouteStep {
    pub instruction: String,
    pub road: String,
    pub distance_m: f64,
    pub duration_s: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Route {
    pub from_name: String,
    pub to_name: String,
    pub mode: TravelMode,
    pub distance_km: f64,
    pub duration_s: f64,
    pub steps: Vec<RouteStep>,
    pub offline_estimate: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OfflineArea {
    pub id: String,
    pub name: String,
    pub bbox: BoundingBox,
    pub min_zoom: u8,
    pub max_zoom: u8,
    pub tile_count: u64,
    pub estimated_bytes: u64,
    pub cached_tiles: u64,
    pub saved_at_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Viewport {
    pub center_lat: f64,
    pub center_lon: f64,
    pub zoom: u8,
}

impl Default for Viewport {
    fn default() -> Self {
        // Default center: Lisbon, Portugal.
        Self {
            center_lat: 38.7223,
            center_lon: -9.1393,
            zoom: DEFAULT_ZOOM,
        }
    }
}

impl Viewport {
    pub fn new(lat: f64, lon: f64, zoom: u8) -> Self {
        Self {
            center_lat: clamp_lat(lat),
            center_lon: normalize_lon(lon),
            zoom: clamp_zoom(zoom),
        }
    }

    pub fn center(&self) -> Coord {
        Coord::new(self.center_lat, self.center_lon)
    }

    pub fn pan_by(&mut self, dx_px: f64, dy_px: f64) {
        let (cx, cy) = lat_lon_to_frac_tile(self.center_lat, self.center_lon, self.zoom);
        let next = frac_tile_to_lat_lon(cx + dx_px / TILE_SIZE_PX, cy + dy_px / TILE_SIZE_PX, self.zoom);
        self.center_lat = next.lat;
        self.center_lon = next.lon;
    }

    pub fn zoom_in(&mut self) -> bool {
        if self.zoom < MAX_ZOOM {
            self.zoom += 1;
            true
        } else {
            false
        }
    }

    pub fn zoom_out(&mut self) -> bool {
        if self.zoom > MIN_ZOOM {
            self.zoom -= 1;
            true
        } else {
            false
        }
    }

    pub fn center_on(&mut self, lat: f64, lon: f64, zoom: Option<u8>) {
        self.center_lat = clamp_lat(lat);
        self.center_lon = normalize_lon(lon);
        if let Some(z) = zoom {
            self.zoom = clamp_zoom(z);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocationOutcome {
    NeedsConsent,
    Allowed,
}

/// Built-in offline starter gazetteer (major Portuguese & world cities/landmarks).
pub fn starter_places() -> Vec<Place> {
    let entries = [
        ("lisbon", "Lisboa", "Capital", "Portugal", 38.7223, -9.1393),
        ("lisbon-comercio", "Praça do Comércio", "Landmark", "Portugal", 38.7078, -9.1366),
        ("lisbon-belem", "Torre de Belém", "Monument", "Portugal", 38.6916, -9.2160),
        ("porto", "Porto", "City", "Portugal", 41.1579, -8.6291),
        ("porto-ribeira", "Ribeira do Porto", "Landmark", "Portugal", 41.1406, -8.6130),
        ("coimbra", "Coimbra", "City", "Portugal", 40.2033, -8.4103),
        ("faro", "Faro", "City", "Portugal", 37.0194, -7.9322),
        ("braga", "Braga", "City", "Portugal", 41.5454, -8.4265),
        ("aveiro", "Aveiro", "City", "Portugal", 40.6405, -8.6538),
        ("evora", "Évora", "Heritage City", "Portugal", 38.5714, -7.9135),
        ("sintra", "Sintra", "Town", "Portugal", 38.7979, -9.3906),
        ("funchal", "Funchal", "Madeira", "Portugal", 32.6669, -16.9241),
        ("ponta-delgada", "Ponta Delgada", "Açores", "Portugal", 37.7412, -25.6756),
        ("madrid", "Madrid", "Capital", "Spain", 40.4168, -3.7038),
        ("paris", "Paris", "Capital", "France", 48.8566, 2.3522),
        ("london", "London", "Capital", "United Kingdom", 51.5072, -0.1276),
        ("rome", "Roma", "Capital", "Italy", 41.9028, 12.4964),
        ("berlin", "Berlin", "Capital", "Germany", 52.5200, 13.4050),
        ("new-york", "New York", "City", "United States", 40.7128, -74.0060),
        ("tokyo", "Tokyo", "Capital", "Japan", 35.6762, 139.6503),
        ("rio", "Rio de Janeiro", "City", "Brazil", -22.9068, -43.1729),
    ];
    entries
        .into_iter()
        .map(|(id, name, category, country, lat, lon)| Place {
            id: id.to_string(),
            name: name.to_string(),
            category: category.to_string(),
            country: country.to_string(),
            lat,
            lon,
            saved: false,
        })
        .collect()
}

/// Searches saved places first, then the built-in offline gazetteer.
pub fn search_local(query: &str, saved: &[Place]) -> Vec<Place> {
    let q = query.trim().to_lowercase();
    let mut results = Vec::new();
    let mut seen_ids = Vec::new();

    for p in saved {
        if q.is_empty() || matches_place(p, &q) {
            seen_ids.push(p.id.clone());
            let mut item = p.clone();
            item.saved = true;
            results.push(item);
        }
    }

    for mut p in starter_places() {
        if seen_ids.iter().any(|id| id == &p.id) {
            continue;
        }
        if q.is_empty() || matches_place(&p, &q) {
            p.saved = saved.iter().any(|s| s.id == p.id);
            results.push(p);
        }
    }
    results
}

fn matches_place(p: &Place, q_lower: &str) -> bool {
    let name = p.name.to_lowercase();
    let cat = p.category.to_lowercase();
    let country = p.country.to_lowercase();
    name.contains(q_lower)
        || cat.contains(q_lower)
        || country.contains(q_lower)
        || (q_lower == "lisbon" && name.contains("lisboa"))
        || (q_lower == "rome" && name.contains("roma"))
}

/// Parses an OpenStreetMap Nominatim `/search?format=json` response array.
pub fn parse_nominatim_json(json: &str) -> Result<Vec<Place>, String> {
    let items: Vec<serde_json::Value> =
        serde_json::from_str(json).map_err(|e| format!("invalid nominatim json: {e}"))?;
    let mut places = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let lat = parse_f64_field(&item["lat"])
            .ok_or_else(|| format!("missing lat at item {idx}"))?;
        let lon = parse_f64_field(&item["lon"])
            .ok_or_else(|| format!("missing lon at item {idx}"))?;
        let display = item["display_name"]
            .as_str()
            .unwrap_or("")
            .trim();
        if display.is_empty() {
            continue;
        }
        let mut parts = display.split(',').map(str::trim);
        let name = parts.next().unwrap_or(display).to_string();
        let country = display
            .rsplit(',')
            .next()
            .map(str::trim)
            .filter(|c| *c != name)
            .unwrap_or("")
            .to_string();
        let category = item["type"]
            .as_str()
            .or_else(|| item["class"].as_str())
            .unwrap_or("Place")
            .to_string();
        let id = item["place_id"]
            .as_i64()
            .map(|n| format!("osm-{n}"))
            .or_else(|| item["osm_id"].as_i64().map(|n| format!("osm-{n}")))
            .unwrap_or_else(|| format!("osm-{idx}-{lat:.4}-{lon:.4}"));
        places.push(Place {
            id,
            name,
            category,
            country,
            lat: clamp_lat(lat),
            lon: normalize_lon(lon),
            saved: false,
        });
    }
    Ok(places)
}

fn parse_f64_field(v: &serde_json::Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok()))
        .filter(|n| n.is_finite())
}

/// Parses an OSRM `/route/v1/...` JSON response into a turn-by-turn `Route`.
pub fn parse_osrm_route_json(
    json: &str,
    from_name: &str,
    to_name: &str,
    mode: TravelMode,
) -> Result<Route, String> {
    let root: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("invalid osrm json: {e}"))?;
    let route = root["routes"]
        .as_array()
        .and_then(|r| r.first())
        .ok_or_else(|| "no routes in osrm response".to_string())?;
    let distance_m = route["distance"]
        .as_f64()
        .ok_or_else(|| "missing route distance".to_string())?;
    let duration_s = route["duration"]
        .as_f64()
        .ok_or_else(|| "missing route duration".to_string())?;

    let mut steps = Vec::new();
    if let Some(legs) = route["legs"].as_array() {
        for leg in legs {
            if let Some(raw_steps) = leg["steps"].as_array() {
                for step in raw_steps {
                    let m_type = step["maneuver"]["type"].as_str().unwrap_or("continue");
                    let m_mod = step["maneuver"]["modifier"].as_str().unwrap_or("");
                    let road = step["name"].as_str().unwrap_or("").trim().to_string();
                    let instruction = format_maneuver(m_type, m_mod, &road);
                    let dist = step["distance"].as_f64().unwrap_or(0.0).max(0.0);
                    let dur = step["duration"].as_f64().unwrap_or(0.0).max(0.0);
                    steps.push(RouteStep {
                        instruction,
                        road,
                        distance_m: dist,
                        duration_s: dur,
                    });
                }
            }
        }
    }

    Ok(Route {
        from_name: from_name.to_string(),
        to_name: to_name.to_string(),
        mode,
        distance_km: (distance_m / 1000.0).max(0.0),
        duration_s: duration_s.max(0.0),
        steps,
        offline_estimate: false,
    })
}

fn format_maneuver(m_type: &str, modifier: &str, road: &str) -> String {
    let action = match (m_type, modifier) {
        ("depart", "") => "Depart".to_string(),
        ("depart", m) => format!("Head {m}"),
        ("arrive", _) => "Arrive at destination".to_string(),
        ("turn", m) if !m.is_empty() => format!("Turn {m}"),
        ("roundabout", _) => "Enter roundabout".to_string(),
        ("merge", m) if !m.is_empty() => format!("Merge {m}"),
        ("fork", m) if !m.is_empty() => format!("Keep {m}"),
        (_, m) if !m.is_empty() => format!("Continue {m}"),
        _ => "Continue".to_string(),
    };
    if road.is_empty() || m_type == "arrive" {
        action
    } else {
        format!("{action} on {road}")
    }
}

/// Offline straight-line route estimate when network routing is unavailable.
pub fn offline_route(from: &Place, to: &Place, mode: TravelMode) -> Route {
    // Multiply great-circle distance by a mild detour factor (1.22) for realistic road ETA.
    let straight_km = haversine_km(from.coord(), to.coord());
    let est_km = straight_km * 1.22;
    let duration_s = if est_km <= 0.001 {
        60.0
    } else {
        (est_km / mode.fallback_kmh()) * 3600.0
    };
    let bearing = cardinal_bearing(from.coord(), to.coord());
    let steps = vec![
        RouteStep {
            instruction: format!("Depart {}", from.name),
            road: from.name.clone(),
            distance_m: 0.0,
            duration_s: 0.0,
        },
        RouteStep {
            instruction: format!("Head {bearing} toward {}", to.name),
            road: String::new(),
            distance_m: est_km * 1000.0,
            duration_s,
        },
        RouteStep {
            instruction: format!("Arrive at {}", to.name),
            road: to.name.clone(),
            distance_m: 0.0,
            duration_s: 0.0,
        },
    ];
    Route {
        from_name: from.name.clone(),
        to_name: to.name.clone(),
        mode,
        distance_km: est_km,
        duration_s,
        steps,
        offline_estimate: true,
    }
}

fn cardinal_bearing(a: Coord, b: Coord) -> &'static str {
    let d_lat = b.lat - a.lat;
    let d_lon = b.lon - a.lon;
    let angle = d_lon.atan2(d_lat).to_degrees().rem_euclid(360.0);
    match angle {
        x if !(22.5..337.5).contains(&x) => "north",
        x if x < 67.5 => "northeast",
        x if x < 112.5 => "east",
        x if x < 157.5 => "southeast",
        x if x < 202.5 => "south",
        x if x < 247.5 => "southwest",
        x if x < 292.5 => "west",
        _ => "northwest",
    }
}

/// Optional online Nominatim lookup via `curl`, respecting OpenStreetMap's User-Agent policy.
pub fn fetch_nominatim(query: &str) -> Result<Vec<Place>, String> {
    let encoded = percent_encode(query.trim());
    if encoded.is_empty() {
        return Ok(Vec::new());
    }
    let url = format!(
        "https://nominatim.openstreetmap.org/search?format=json&limit=8&q={encoded}"
    );
    let body = curl_get(&url)?;
    parse_nominatim_json(&body)
}

/// Optional online OSRM turn-by-turn routing via `curl`.
pub fn fetch_osrm_route(from: &Place, to: &Place, mode: TravelMode) -> Result<Route, String> {
    let url = format!(
        "https://router.project-osrm.org/route/v1/{}/{:.6},{:.6};{:.6},{:.6}?overview=false&steps=true",
        mode.osrm_profile(),
        from.lon,
        from.lat,
        to.lon,
        to.lat
    );
    let body = curl_get(&url)?;
    parse_osrm_route_json(&body, &from.name, &to.name, mode)
}

/// Optional tile download into `tiles/{z}/{x}/{y}.png` via `curl`.
pub fn download_tile(tile: TileCoord, tiles_dir: &Path) -> Result<PathBuf, String> {
    let dest = tile_cache_path(tiles_dir, tile);
    if dest.exists() {
        return Ok(dest);
    }
    let url = osm_tile_url(tile);
    let output = Command::new("curl")
        .args(["-fsSL", "--max-time", "5", "-A", USER_AGENT, &url])
        .output()
        .map_err(|e| format!("curl unavailable: {e}"))?;
    if !output.status.success() {
        return Err(format!("tile fetch failed ({})", output.status));
    }
    paths::write_bytes(&dest, &output.stdout).map_err(|e| format!("tile save failed: {e}"))?;
    Ok(dest)
}

fn curl_get(url: &str) -> Result<String, String> {
    let output = Command::new("curl")
        .args(["-fsSL", "--max-time", "5", "-A", USER_AGENT, url])
        .output()
        .map_err(|e| format!("curl unavailable: {e}"))?;
    if !output.status.success() {
        return Err(format!("http request failed ({})", output.status));
    }
    String::from_utf8(output.stdout).map_err(|e| format!("invalid utf-8 response: {e}"))
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub struct MapsState {
    pub data_dir: PathBuf,
    storage: Storage,
    pub viewport: Viewport,
    pub saved_places: Vec<Place>,
    pub deleted_place: Option<(usize, Place)>,
    pub offline_areas: Vec<OfflineArea>,
    /// Explicit consent-only location flag. Defaults to `false`.
    pub location_allowed: bool,
    pub selected_place: Option<Place>,
    pub active_route: Option<Route>,
}

impl MapsState {
    pub fn open() -> Self {
        let data_dir = paths::app_data().join(APP_ID);
        Self::open_in(data_dir, Storage::open(APP_ID))
    }

    pub fn open_in(data_dir: PathBuf, storage: Storage) -> Self {
        let saved_places: Vec<Place> = read_json(&data_dir.join("places.json")).unwrap_or_default();
        let offline_areas: Vec<OfflineArea> =
            read_json(&data_dir.join("offline.json")).unwrap_or_default();
        let location_allowed = storage
            .get("location_allowed")
            .and_then(|v| v.parse::<bool>().ok())
            .unwrap_or(false);
        let viewport = storage
            .get("viewport")
            .and_then(|v| serde_json::from_str::<Viewport>(v).ok())
            .unwrap_or_default();
        let selected_place = saved_places
            .first()
            .cloned()
            .or_else(|| starter_places().into_iter().next());
        Self {
            data_dir,
            storage,
            viewport,
            saved_places,
            deleted_place: None,
            offline_areas,
            location_allowed,
            selected_place,
            active_route: None,
        }
    }

    pub fn tiles_dir(&self) -> PathBuf {
        self.data_dir.join("tiles")
    }

    pub fn places_path(&self) -> PathBuf {
        self.data_dir.join("places.json")
    }

    pub fn offline_path(&self) -> PathBuf {
        self.data_dir.join("offline.json")
    }

    pub fn save_viewport(&mut self) -> bool {
        let json = serde_json::to_string(&self.viewport).unwrap_or_default();
        self.storage.set("viewport", &json)
    }

    /// Never queries GNSS without explicit user consent.
    pub fn request_location(&self) -> LocationOutcome {
        if !self.location_allowed {
            LocationOutcome::NeedsConsent
        } else {
            LocationOutcome::Allowed
        }
    }

    pub fn set_location_consent(&mut self, allowed: bool) -> bool {
        self.location_allowed = allowed;
        self.storage
            .set("location_allowed", if allowed { "true" } else { "false" })
    }

    pub fn is_saved(&self, id: &str) -> bool {
        self.saved_places.iter().any(|p| p.id == id)
    }

    pub fn save_place(&mut self, mut place: Place) -> bool {
        place.saved = true;
        self.saved_places.retain(|p| p.id != place.id);
        self.saved_places.insert(0, place.clone());
        if let Some(sel) = &mut self.selected_place {
            if sel.id == place.id {
                sel.saved = true;
            }
        }
        self.persist_places()
    }

    pub fn remove_saved_place(&mut self, id: &str) -> bool {
        if let Some(pos) = self.saved_places.iter().position(|p| p.id == id) {
            let removed = self.saved_places.remove(pos);
            self.deleted_place = Some((pos, removed));
            if let Some(sel) = &mut self.selected_place {
                if sel.id == id {
                    sel.saved = false;
                }
            }
            self.persist_places()
        } else {
            false
        }
    }

    pub fn undo_remove_place(&mut self) -> bool {
        if let Some((pos, mut place)) = self.deleted_place.take() {
            place.saved = true;
            let idx = pos.min(self.saved_places.len());
            self.saved_places.insert(idx, place.clone());
            if let Some(sel) = &mut self.selected_place {
                if sel.id == place.id {
                    sel.saved = true;
                }
            }
            self.persist_places()
        } else {
            false
        }
    }

    fn persist_places(&self) -> bool {
        let json = serde_json::to_string_pretty(&self.saved_places).unwrap_or_default();
        paths::write_atomic(&self.places_path(), &json).is_ok()
    }

    /// Estimates the tile count and cache size for the current viewport.
    pub fn current_area_estimate(&self, width_px: f64, height_px: f64) -> (BoundingBox, u8, u8, u64, u64) {
        let min_z = self.viewport.zoom;
        let max_z = (min_z + 1).min(MAX_ZOOM);
        let bbox = viewport_bbox(self.viewport.center(), min_z, width_px, height_px);
        let count = count_tiles_in_bbox(bbox, min_z, max_z).min(MAX_OFFLINE_TILES_PER_SAVE as u64);
        let bytes = estimate_cache_bytes(count);
        (bbox, min_z, max_z, count, bytes)
    }

    /// Saves the current viewport area for offline use into `offline.json` and
    /// prepares the `tiles/{z}/{x}/{y}.png` cache directory.
    pub fn save_current_offline_area(
        &mut self,
        name: &str,
        width_px: f64,
        height_px: f64,
        fetch_tiles: bool,
    ) -> Result<OfflineArea, String> {
        let (bbox, min_z, max_z, _count, _bytes) = self.current_area_estimate(width_px, height_px);
        let tiles = enumerate_tiles(bbox, min_z, max_z, MAX_OFFLINE_TILES_PER_SAVE);
        let tiles_dir = self.tiles_dir();
        fs::create_dir_all(&tiles_dir).map_err(|e| format!("failed to create tiles dir: {e}"))?;

        let mut cached_tiles = 0u64;
        if fetch_tiles {
            for tile in &tiles {
                if download_tile(*tile, &tiles_dir).is_ok() {
                    cached_tiles += 1;
                }
            }
        } else {
            for tile in &tiles {
                if tile_cache_path(&tiles_dir, *tile).exists() {
                    cached_tiles += 1;
                }
            }
        }

        let tile_count = tiles.len() as u64;
        let area = OfflineArea {
            id: format!("area-{}", now_ms()),
            name: if name.trim().is_empty() {
                format!("Area z{min_z}")
            } else {
                name.trim().to_string()
            },
            bbox,
            min_zoom: min_z,
            max_zoom: max_z,
            tile_count,
            estimated_bytes: estimate_cache_bytes(tile_count),
            cached_tiles,
            saved_at_ms: now_ms(),
        };
        self.offline_areas.insert(0, area.clone());
        if !self.persist_offline_areas() {
            return Err("failed to save offline.json".to_string());
        }
        Ok(area)
    }

    pub fn clear_offline_cache(&mut self) -> bool {
        self.offline_areas.clear();
        let tiles_dir = self.tiles_dir();
        if tiles_dir.exists() {
            let _ = fs::remove_dir_all(&tiles_dir);
        }
        self.persist_offline_areas()
    }

    fn persist_offline_areas(&self) -> bool {
        let json = serde_json::to_string_pretty(&self.offline_areas).unwrap_or_default();
        paths::write_atomic(&self.offline_path(), &json).is_ok()
    }

    /// Resolves a place name against saved places and the starter gazetteer.
    pub fn resolve_place(&self, query: &str) -> Option<Place> {
        search_local(query, &self.saved_places).into_iter().next()
    }

    /// Computes a route between `from_query` and `to_query`, resolving unknown
    /// places via Nominatim when `try_online` is true, and falling back cleanly
    /// to an offline haversine estimate when network routing is unavailable.
    pub fn compute_route(
        &mut self,
        from_query: &str,
        to_query: &str,
        mode: TravelMode,
        try_online: bool,
    ) -> Result<Route, String> {
        let route = if try_online {
            compute_route_with(
                from_query,
                to_query,
                mode,
                &self.saved_places,
                fetch_nominatim,
                fetch_osrm_route,
            )?
        } else {
            compute_route_with(
                from_query,
                to_query,
                mode,
                &self.saved_places,
                |_| Err("offline".to_string()),
                |_, _, _| Err("offline".to_string()),
            )?
        };
        self.active_route = Some(route.clone());
        Ok(route)
    }
}

/// Resolves a place name locally first, then via `remote_lookup` if not found locally.
pub fn resolve_place_with<F>(query: &str, saved: &[Place], remote_lookup: F) -> Option<Place>
where
    F: FnOnce(&str) -> Result<Vec<Place>, String>,
{
    if let Some(local) = search_local(query, saved).into_iter().next() {
        return Some(local);
    }
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return None;
    }
    remote_lookup(trimmed).ok()?.into_iter().next()
}

/// Computes a route between `from_query` and `to_query` using local places first,
/// falling back to `geocode` (Nominatim) for unknown places and `fetch_route` (OSRM)
/// with an automatic offline haversine estimate fallback if routing fails.
pub fn compute_route_with<FG, FR>(
    from_query: &str,
    to_query: &str,
    mode: TravelMode,
    saved: &[Place],
    geocode: FG,
    fetch_route: FR,
) -> Result<Route, String>
where
    FG: Fn(&str) -> Result<Vec<Place>, String>,
    FR: Fn(&Place, &Place, TravelMode) -> Result<Route, String>,
{
    let from = resolve_place_with(from_query, saved, |q| geocode(q))
        .ok_or_else(|| format!("unknown origin: {from_query}"))?;
    let to = resolve_place_with(to_query, saved, |q| geocode(q))
        .ok_or_else(|| format!("unknown destination: {to_query}"))?;
    let route = fetch_route(&from, &to, mode).unwrap_or_else(|_| offline_route(&from, &to, mode));
    Ok(route)
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nominatim_json_parsing() {
        let sample = r#"[
            {
                "place_id": 1042,
                "lat": "38.7077507",
                "lon": "-9.1365919",
                "display_name": "Praça do Comércio, Santa Maria Maior, Lisboa, Portugal",
                "class": "place",
                "type": "square"
            },
            {
                "place_id": 2099,
                "lat": "41.1579438",
                "lon": "-8.6291053",
                "display_name": "Porto, Norte, Portugal",
                "class": "boundary",
                "type": "city"
            }
        ]"#;
        let places = parse_nominatim_json(sample).unwrap();
        assert_eq!(places.len(), 2);
        assert_eq!(places[0].id, "osm-1042");
        assert_eq!(places[0].name, "Praça do Comércio");
        assert_eq!(places[0].category, "square");
        assert_eq!(places[0].country, "Portugal");
        assert!((places[0].lat - 38.70775).abs() < 1e-4);
        assert_eq!(places[1].name, "Porto");
    }

    #[test]
    fn osrm_route_json_parsing() {
        let sample = r#"{
            "code": "Ok",
            "routes": [{
                "distance": 4250.5,
                "duration": 612.0,
                "legs": [{
                    "steps": [
                        {
                            "distance": 1200.0,
                            "duration": 180.0,
                            "name": "Avenida da Liberdade",
                            "maneuver": { "type": "depart", "modifier": "north" }
                        },
                        {
                            "distance": 3050.5,
                            "duration": 432.0,
                            "name": "Rua Augusta",
                            "maneuver": { "type": "turn", "modifier": "right" }
                        },
                        {
                            "distance": 0.0,
                            "duration": 0.0,
                            "name": "",
                            "maneuver": { "type": "arrive" }
                        }
                    ]
                }]
            }]
        }"#;
        let route = parse_osrm_route_json(sample, "Lisboa", "Belém", TravelMode::Walk).unwrap();
        assert!(!route.offline_estimate);
        assert!((route.distance_km - 4.2505).abs() < 1e-4);
        assert_eq!(route.duration_s, 612.0);
        assert_eq!(route.steps.len(), 3);
        assert_eq!(route.steps[0].instruction, "Head north on Avenida da Liberdade");
        assert_eq!(route.steps[1].instruction, "Turn right on Rua Augusta");
        assert_eq!(route.steps[2].instruction, "Arrive at destination");
    }

    #[test]
    fn consent_first_location_and_persistence() {
        let tmp = tempfile::tempdir().unwrap();
        std::env::set_var("XDG_DATA_HOME", tmp.path().join("data"));
        let mut state = MapsState::open_in(tmp.path().join("maps"), Storage::open(APP_ID));

        // Default: location access is OFF and must ask consent.
        assert!(!state.location_allowed);
        assert_eq!(state.request_location(), LocationOutcome::NeedsConsent);

        // Once allowed, it may look.
        assert!(state.set_location_consent(true));
        assert_eq!(state.request_location(), LocationOutcome::Allowed);

        // Save a place, verify atomic places.json persistence, delete, and undo.
        let porto = search_local("Porto", &[]).into_iter().next().unwrap();
        assert!(state.save_place(porto.clone()));
        assert!(state.places_path().exists());
        assert_eq!(state.saved_places.len(), 1);

        let reloaded = MapsState::open_in(tmp.path().join("maps"), Storage::open(APP_ID));
        assert!(reloaded.location_allowed);
        assert_eq!(reloaded.saved_places.len(), 1);
        assert_eq!(reloaded.saved_places[0].name, "Porto");

        assert!(state.remove_saved_place(&porto.id));
        assert!(state.saved_places.is_empty());
        assert!(state.undo_remove_place());
        assert_eq!(state.saved_places.len(), 1);

        // Offline area save & clear
        let area = state
            .save_current_offline_area("Lisboa Center", 448.0, 320.0, false)
            .unwrap();
        assert!(area.tile_count > 0);
        assert!(state.offline_path().exists());
        assert!(state.tiles_dir().exists());
        assert!(state.clear_offline_cache());
        assert!(state.offline_areas.is_empty());
    }

    #[test]
    fn viewport_pan_and_zoom() {
        let mut vp = Viewport::default();
        let orig_lat = vp.center_lat;
        let orig_lon = vp.center_lon;
        vp.pan_by(128.0, -64.0);
        assert!(vp.center_lon > orig_lon);
        assert!(vp.center_lat > orig_lat);
        assert!(vp.zoom_in());
        assert_eq!(vp.zoom, DEFAULT_ZOOM + 1);
        assert!(vp.zoom_out());
        assert_eq!(vp.zoom, DEFAULT_ZOOM);
    }

    #[test]
    fn route_resolution_uses_nominatim_and_falls_back_offline() {
        let nominatim_mock = |q: &str| -> Result<Vec<Place>, String> {
            match q {
                "Guimarães" => Ok(vec![Place {
                    id: "osm-501".into(),
                    name: "Guimarães".into(),
                    category: "city".into(),
                    country: "Portugal".into(),
                    lat: 41.4425,
                    lon: -8.2918,
                    saved: false,
                }]),
                "Viana do Castelo" => Ok(vec![Place {
                    id: "osm-502".into(),
                    name: "Viana do Castelo".into(),
                    category: "city".into(),
                    country: "Portugal".into(),
                    lat: 41.6932,
                    lon: -8.8329,
                    saved: false,
                }]),
                _ => Ok(Vec::new()),
            }
        };

        // 1. Both places are not in starter_places -> resolved via Nominatim, routed via OSRM mock.
        let online_route = compute_route_with(
            "Guimarães",
            "Viana do Castelo",
            TravelMode::Drive,
            &[],
            nominatim_mock,
            |from, to, mode| {
                Ok(Route {
                    from_name: from.name.clone(),
                    to_name: to.name.clone(),
                    mode,
                    distance_km: 68.4,
                    duration_s: 3300.0,
                    steps: vec![RouteStep {
                        instruction: "Head west on A11".into(),
                        road: "A11".into(),
                        distance_m: 68_400.0,
                        duration_s: 3300.0,
                    }],
                    offline_estimate: false,
                })
            },
        )
        .unwrap();
        assert!(!online_route.offline_estimate);
        assert_eq!(online_route.from_name, "Guimarães");
        assert_eq!(online_route.to_name, "Viana do Castelo");
        assert!((online_route.distance_km - 68.4).abs() < 1e-3);

        // 2. Nominatim resolves destination, OSRM fails -> graceful offline route estimate.
        let fallback_route = compute_route_with(
            "Porto",
            "Guimarães",
            TravelMode::Cycle,
            &[],
            nominatim_mock,
            |_, _, _| Err("osrm unreachable".into()),
        )
        .unwrap();
        assert!(fallback_route.offline_estimate);
        assert_eq!(fallback_route.from_name, "Porto");
        assert_eq!(fallback_route.to_name, "Guimarães");
        assert!(fallback_route.distance_km > 30.0);

        // 3. Offline with unknown destination returns an error cleanly.
        let missing = compute_route_with(
            "Porto",
            "Unknown Village",
            TravelMode::Walk,
            &[],
            |_| Err("offline".into()),
            |_, _, _| Err("offline".into()),
        );
        assert!(missing.is_err());
    }
}
