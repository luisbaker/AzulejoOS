// SPDX-License-Identifier: MIT
//! Pure weather model: manual city selection (zero tracking, zero location
//! permissions), offline-first forecast cache, Open-Meteo JSON parser,
//! °C/°F formatting, and live-tile updates.

use std::{fs, io, path::PathBuf, process::Command};

use azulejo::{dates, paths, phone::now_ms, tr, Tile};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unit {
    #[default]
    Celsius,
    Fahrenheit,
}

impl Unit {
    pub fn toggle(self) -> Self {
        match self {
            Unit::Celsius => Unit::Fahrenheit,
            Unit::Fahrenheit => Unit::Celsius,
        }
    }

    pub fn symbol(self) -> &'static str {
        match self {
            Unit::Celsius => "°C",
            Unit::Fahrenheit => "°F",
        }
    }

    pub fn convert(self, celsius: f64) -> f64 {
        match self {
            Unit::Celsius => celsius,
            Unit::Fahrenheit => celsius * 9.0 / 5.0 + 32.0,
        }
    }

    pub fn format_temp(self, celsius: f64) -> String {
        let value = self.convert(celsius).round() as i32;
        format!("{value}°")
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct City {
    pub name: String,
    pub region: String,
    pub lat: f64,
    pub lon: f64,
}

impl City {
    pub fn lisbon() -> Self {
        City {
            name: "Lisbon".into(),
            region: "Portugal".into(),
            lat: 38.7223,
            lon: -9.1393,
        }
    }

    pub fn coords_label(&self) -> String {
        format!("{:.2}, {:.2}", self.lat, self.lon)
    }
}

pub fn validate_coords(lat: f64, lon: f64) -> bool {
    lat.is_finite()
        && lon.is_finite()
        && (-90.0..=90.0).contains(&lat)
        && (-180.0..=180.0).contains(&lon)
}

/// Built-in offline starter list of Portuguese and world cities.
pub fn starter_cities() -> Vec<City> {
    const LIST: &[(&str, &str, f64, f64)] = &[
        ("Lisbon", "Portugal", 38.7223, -9.1393),
        ("Porto", "Portugal", 41.1579, -8.6291),
        ("Faro", "Portugal", 37.0194, -7.9304),
        ("Funchal", "Madeira, Portugal", 32.6669, -16.9241),
        ("Ponta Delgada", "Azores, Portugal", 37.7412, -25.6756),
        ("Coimbra", "Portugal", 40.2033, -8.4103),
        ("Braga", "Portugal", 41.5454, -8.4265),
        ("Madrid", "Spain", 40.4168, -3.7038),
        ("London", "United Kingdom", 51.5074, -0.1278),
        ("Paris", "France", 48.8566, 2.3522),
        ("Berlin", "Germany", 52.5200, 13.4050),
        ("Rome", "Italy", 41.9028, 12.4964),
        ("New York", "United States", 40.7128, -74.0060),
        ("São Paulo", "Brazil", -23.5505, -46.6333),
        ("Luanda", "Angola", -8.8390, 13.2894),
        ("Praia", "Cabo Verde", 14.9330, -23.5133),
        ("Tokyo", "Japan", 35.6762, 139.6503),
        ("Sydney", "Australia", -33.8688, 151.2093),
    ];
    LIST.iter()
        .map(|&(name, region, lat, lon)| City {
            name: name.into(),
            region: region.into(),
            lat,
            lon,
        })
        .collect()
}

/// Filters custom and starter cities by name or region.
pub fn search_cities(query: &str, custom: &[City]) -> Vec<City> {
    let q = query.trim().to_lowercase();
    let mut all = Vec::with_capacity(custom.len() + 18);
    all.extend(custom.iter().cloned());
    for c in starter_cities() {
        if !all.iter().any(|existing| existing.name.eq_ignore_ascii_case(&c.name)) {
            all.push(c);
        }
    }
    if q.is_empty() {
        return all;
    }
    all.into_iter()
        .filter(|c| c.name.to_lowercase().contains(&q) || c.region.to_lowercase().contains(&q))
        .collect()
}

/// Maps a WMO weather interpretation code to a translatable label.
pub fn condition_label(code: u32) -> String {
    let key = match code {
        0 => "Clear sky",
        1 => "Mainly clear",
        2 => "Partly cloudy",
        3 => "Overcast",
        45 | 48 => "Fog",
        51 | 53 | 55 | 56 | 57 => "Drizzle",
        61 | 63 | 65 => "Rain",
        66 | 67 => "Freezing rain",
        71 | 73 | 75 | 77 => "Snow",
        80 | 81 | 82 => "Rain showers",
        85 | 86 => "Snow showers",
        95 | 96 | 99 => "Thunderstorm",
        _ => "Unknown",
    };
    tr(key)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DailyForecast {
    pub date: String,
    pub code: u32,
    pub high_c: f64,
    pub low_c: f64,
    #[serde(default)]
    pub precip_prob: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Forecast {
    pub temp_c: f64,
    pub feels_like_c: f64,
    pub humidity: u32,
    pub wind_kmh: f64,
    pub code: u32,
    pub high_c: f64,
    pub low_c: f64,
    pub daily: Vec<DailyForecast>,
    pub updated_ms: i64,
}

/// Parses an Open-Meteo `/v1/forecast` JSON response.
pub fn parse_forecast(json: &str, updated_ms: i64) -> Result<Forecast, String> {
    let v: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("invalid json: {e}"))?;
    let current = v
        .get("current")
        .ok_or_else(|| "missing current weather".to_string())?;
    let temp_c = current
        .get("temperature_2m")
        .and_then(|x| x.as_f64())
        .ok_or_else(|| "missing temperature_2m".to_string())?;
    let feels_like_c = current
        .get("apparent_temperature")
        .and_then(|x| x.as_f64())
        .unwrap_or(temp_c);
    let humidity = current
        .get("relative_humidity_2m")
        .and_then(|x| x.as_u64())
        .unwrap_or(0)
        .min(100) as u32;
    let wind_kmh = current
        .get("wind_speed_10m")
        .and_then(|x| x.as_f64())
        .unwrap_or(0.0);
    let code = current
        .get("weather_code")
        .and_then(|x| x.as_u64())
        .unwrap_or(0) as u32;

    let mut daily = Vec::new();
    if let Some(d) = v.get("daily") {
        let times = d.get("time").and_then(|x| x.as_array());
        let codes = d.get("weather_code").and_then(|x| x.as_array());
        let highs = d.get("temperature_2m_max").and_then(|x| x.as_array());
        let lows = d.get("temperature_2m_min").and_then(|x| x.as_array());
        let rains = d
            .get("precipitation_probability_max")
            .and_then(|x| x.as_array());

        if let (Some(times), Some(highs), Some(lows)) = (times, highs, lows) {
            let count = times.len().min(highs.len()).min(lows.len()).min(5);
            for i in 0..count {
                let Some(date) = times[i].as_str() else {
                    continue;
                };
                let (Some(high_c), Some(low_c)) = (highs[i].as_f64(), lows[i].as_f64()) else {
                    continue;
                };
                let day_code = codes
                    .and_then(|c| c.get(i))
                    .and_then(|x| x.as_u64())
                    .unwrap_or(code as u64) as u32;
                let precip_prob = rains
                    .and_then(|r| r.get(i))
                    .and_then(|x| x.as_u64())
                    .unwrap_or(0)
                    .min(100) as u32;
                daily.push(DailyForecast {
                    date: date.into(),
                    code: day_code,
                    high_c,
                    low_c,
                    precip_prob,
                });
            }
        }
    }

    let high_c = daily.first().map(|d| d.high_c).unwrap_or(temp_c);
    let low_c = daily.first().map(|d| d.low_c).unwrap_or(temp_c);

    Ok(Forecast {
        temp_c,
        feels_like_c,
        humidity,
        wind_kmh,
        code,
        high_c,
        low_c,
        daily,
        updated_ms,
    })
}

pub fn open_meteo_url(city: &City) -> String {
    format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.4}&longitude={:.4}&current=temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,weather_code&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max&forecast_days=5&timezone=auto",
        city.lat, city.lon
    )
}

/// Fetches a live forecast from Open-Meteo using system `curl`.
pub fn fetch_forecast(city: &City) -> Result<Forecast, String> {
    let url = open_meteo_url(city);
    let output = Command::new("curl")
        .args(["-fsS", "--max-time", "8", &url])
        .output()
        .map_err(|e| format!("curl unavailable: {e}"))?;
    if !output.status.success() {
        return Err("network request failed".into());
    }
    let body = String::from_utf8(output.stdout).map_err(|e| format!("utf8 error: {e}"))?;
    parse_forecast(&body, now_ms())
}

/// Formats a `YYYY-MM-DD` date string as a localized short weekday + day, e.g. "Sat 26".
pub fn short_day_label(date_str: &str) -> String {
    let mut parts = date_str.split('-');
    let (Some(y), Some(m), Some(d)) = (
        parts.next().and_then(|s| s.parse::<i32>().ok()),
        parts.next().and_then(|s| s.parse::<u32>().ok()),
        parts.next().and_then(|s| s.parse::<u32>().ok()),
    ) else {
        return date_str.to_string();
    };
    let y_adj = y as i64 - if m <= 2 { 1 } else { 0 };
    let era = y_adj.div_euclid(400);
    let yoe = y_adj.rem_euclid(400) as u64;
    let m64 = m as u64;
    let doy = (153 * (if m64 > 2 { m64 - 3 } else { m64 + 9 }) + 2) / 5 + d as u64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe as i64 - 719_468;
    let weekday = (days + 3).rem_euclid(7) as usize;
    format!("{} {d}", dates::short_day(weekday))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WeatherData {
    pub city: City,
    #[serde(default)]
    pub unit: Unit,
    #[serde(default)]
    pub custom_cities: Vec<City>,
    #[serde(default)]
    pub forecast: Option<Forecast>,
    #[serde(default)]
    pub cached_city: Option<String>,
}

impl Default for WeatherData {
    fn default() -> Self {
        WeatherData {
            city: City::lisbon(),
            unit: Unit::Celsius,
            custom_cities: Vec::new(),
            forecast: None,
            cached_city: None,
        }
    }
}

pub struct WeatherStore {
    path: PathBuf,
    pub data: WeatherData,
}

impl WeatherStore {
    pub fn default_path() -> PathBuf {
        paths::app_data().join("azulejo.weather").join("weather.json")
    }

    pub fn open() -> Self {
        Self::open_at(Self::default_path())
    }

    pub fn open_at(path: PathBuf) -> Self {
        let data = fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        WeatherStore { path, data }
    }

    pub fn save(&self) -> io::Result<()> {
        let json = serde_json::to_string_pretty(&self.data).map_err(io::Error::other)?;
        paths::write_atomic(&self.path, &json)
    }

    pub fn set_forecast(&mut self, city_name: String, forecast: Forecast) {
        self.data.cached_city = Some(city_name);
        self.data.forecast = Some(forecast);
    }

    pub fn add_custom_city(&mut self, city: City) {
        self.data
            .custom_cities
            .retain(|c| !c.name.eq_ignore_ascii_case(&city.name));
        self.data.custom_cities.insert(0, city.clone());
        self.data.city = city;
    }

    /// Removes a saved city and restores the default if it was selected.
    pub fn remove_custom_city(&mut self, city: &City) -> io::Result<bool> {
        let Some(index) = self.data.custom_cities.iter().position(|saved| saved == city) else {
            return Ok(false);
        };
        let previous = self.data.clone();
        self.data.custom_cities.remove(index);
        if self.data.city == *city {
            self.data.city = City::lisbon();
        }
        if self.data.cached_city.as_deref() == Some(city.name.as_str()) {
            self.data.cached_city = None;
            self.data.forecast = None;
        }
        if let Err(error) = self.save() {
            self.data = previous;
            return Err(error);
        }
        Ok(true)
    }
}

/// Updates the Weather live tile with current city, temperature, and condition.
pub fn update_tile(tile: &Tile, data: &WeatherData) {
    match &data.forecast {
        Some(f) => {
            let city_name = data.cached_city.as_deref().unwrap_or(&data.city.name);
            let title = format!("{} {}", city_name, data.unit.format_temp(f.temp_c));
            let cond = condition_label(f.code);
            let when = azulejo::when(f.updated_ms);
            let body = if when.is_empty() {
                cond
            } else {
                format!("{cond} · {when}")
            };
            tile.update(0, &title, &body);
        }
        None => {
            tile.update(0, &data.city.name, &tr("Offline — no forecast yet"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_JSON: &str = r#"{
        "current": {
            "temperature_2m": 21.4,
            "apparent_temperature": 20.8,
            "relative_humidity_2m": 62,
            "wind_speed_10m": 14.5,
            "weather_code": 2
        },
        "daily": {
            "time": ["2026-12-26", "2026-12-27", "2026-12-28", "2026-12-29", "2026-12-30"],
            "weather_code": [2, 0, 61, 3, 1],
            "temperature_2m_max": [23.0, 22.1, 18.4, 19.0, 20.5],
            "temperature_2m_min": [14.2, 13.0, 12.1, 11.8, 13.5],
            "precipitation_probability_max": [10, 0, 80, 20, 5]
        }
    }"#;

    #[test]
    fn parses_open_meteo_json() {
        let f = parse_forecast(SAMPLE_JSON, 1_798_252_800_000).unwrap();
        assert!((f.temp_c - 21.4).abs() < 0.01);
        assert_eq!(f.humidity, 62);
        assert_eq!(f.code, 2);
        assert_eq!(f.daily.len(), 5);
        assert_eq!(f.daily[2].precip_prob, 80);
        assert!((f.high_c - 23.0).abs() < 0.01);
        assert!((f.low_c - 14.2).abs() < 0.01);
    }

    #[test]
    fn rejects_invalid_json() {
        assert!(parse_forecast("{bad", 0).is_err());
        assert!(parse_forecast(r#"{"daily":{}}"#, 0).is_err());
    }

    #[test]
    fn celsius_fahrenheit_conversion() {
        assert_eq!(Unit::Celsius.format_temp(21.4), "21°");
        assert_eq!(Unit::Fahrenheit.format_temp(0.0), "32°");
        assert_eq!(Unit::Fahrenheit.format_temp(20.0), "68°");
        assert_eq!(Unit::Fahrenheit.format_temp(-40.0), "-40°");
        assert_eq!(Unit::Celsius.toggle(), Unit::Fahrenheit);
    }

    #[test]
    fn city_search_and_validation() {
        let matches = search_cities("funchal", &[]);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].name, "Funchal");

        let custom = vec![City {
            name: "Évora".into(),
            region: "Portugal".into(),
            lat: 38.5714,
            lon: -7.9135,
        }];
        assert_eq!(search_cities("évora", &custom)[0].name, "Évora");
        assert!(validate_coords(38.72, -9.14));
        assert!(!validate_coords(95.0, 0.0));
        assert!(!validate_coords(0.0, 181.0));
    }

    #[test]
    fn offline_cache_persists_across_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("weather.json");
        let mut store = WeatherStore::open_at(path.clone());
        let f = parse_forecast(SAMPLE_JSON, 1_798_252_800_000).unwrap();
        store.data.unit = Unit::Fahrenheit;
        store.set_forecast("Lisbon".into(), f);
        store.save().unwrap();

        let reloaded = WeatherStore::open_at(path);
        assert_eq!(reloaded.data.unit, Unit::Fahrenheit);
        assert_eq!(reloaded.data.cached_city.as_deref(), Some("Lisbon"));
        assert_eq!(reloaded.data.forecast.as_ref().unwrap().daily.len(), 5);
    }
}
