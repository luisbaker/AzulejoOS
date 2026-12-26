// SPDX-License-Identifier: MIT
use azulejo::paths;
use azulejo_weather::model::{parse_forecast, WeatherStore};
use slint::{ComponentHandle, Model};

const SAMPLE_OPEN_METEO: &str = r#"{
    "current": {
        "temperature_2m": 21.0,
        "apparent_temperature": 20.0,
        "relative_humidity_2m": 60,
        "wind_speed_10m": 12.0,
        "weather_code": 2
    },
    "daily": {
        "time": ["2026-12-26", "2026-12-27", "2026-12-28", "2026-12-29", "2026-12-30"],
        "weather_code": [2, 0, 61, 3, 1],
        "temperature_2m_max": [23.0, 22.0, 18.0, 19.0, 20.0],
        "temperature_2m_min": [14.0, 13.0, 12.0, 11.0, 13.0],
        "precipitation_probability_max": [10, 0, 75, 20, 5]
    }
}"#;

#[test]
fn weather_offline_cache_units_cities_and_tile() {
    let home = tempfile::tempdir().unwrap();
    let d = azulejo::testing::start(home.path());
    azulejo::lang::set("en");

    // Seed offline cached forecast (no network access needed in tests).
    let mut store = WeatherStore::open();
    let forecast = parse_forecast(SAMPLE_OPEN_METEO, azulejo::phone::now_ms()).unwrap();
    store.set_forecast("Lisbon".into(), forecast);
    store.save().unwrap();

    let tile_path = paths::tiles().join("azulejo.weather.json");
    let ui = azulejo_weather::open().unwrap();
    ui.show().unwrap();
    d.wait(300);

    assert!(ui.get_has_forecast());
    assert_eq!(ui.get_city_name().as_str(), "Lisbon");
    assert_eq!(ui.get_temperature().as_str(), "21°");
    assert_eq!(ui.get_daily().row_count(), 5);
    assert!(tile_path.exists());
    let tile_c: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&tile_path).unwrap()).unwrap();
    assert_eq!(tile_c["title"].as_str(), Some("Lisbon 21°"));
    d.shot("weather-en-dark");

    // Toggle to °F and verify display + tile update.
    ui.invoke_toggle_unit();
    d.wait(100);
    assert_eq!(ui.get_temperature().as_str(), "70°");
    assert_eq!(ui.get_unit_symbol().as_str(), "°F");
    let tile_f: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&tile_path).unwrap()).unwrap();
    assert_eq!(tile_f["title"].as_str(), Some("Lisbon 70°"));

    // Filter and pick Porto from starter cities.
    ui.set_tab(1);
    ui.set_city_query("porto".into());
    ui.invoke_filter_cities();
    assert_eq!(ui.get_cities().row_count(), 1);
    ui.invoke_select_city(0);
    d.wait(100);
    assert_eq!(ui.get_city_name().as_str(), "Porto");
    assert_eq!(ui.get_tab(), 0);

    // Add a custom city with coordinates.
    ui.invoke_open_custom_city();
    ui.set_custom_name("Aveiro".into());
    ui.set_custom_region("Portugal".into());
    ui.set_custom_lat("40.64".into());
    ui.set_custom_lon("-8.65".into());
    ui.invoke_save_custom_city();
    d.wait(100);
    assert_eq!(ui.get_city_name().as_str(), "Aveiro");
    drop(ui);

    let mut store = WeatherStore::open();
    let forecast = parse_forecast(SAMPLE_OPEN_METEO, azulejo::phone::now_ms()).unwrap();
    store.set_forecast("Aveiro".into(), forecast);
    store.save().unwrap();

    // Reopen in Portuguese and light theme to verify persistence.
    azulejo::lang::set("pt");
    d.settings(r#"{"light":true}"#);
    let ui = azulejo_weather::open().unwrap();
    ui.show().unwrap();
    d.wait(300);
    assert_eq!(ui.get_city_name().as_str(), "Aveiro");
    assert_eq!(ui.get_unit_symbol().as_str(), "°F");
    d.shot("weather-pt-light");

    // Remove the selected custom city from the filtered list.
    ui.set_tab(1);
    ui.set_city_query("aveiro".into());
    ui.invoke_filter_cities();
    d.wait(300);
    d.tap(&ui, "remover Aveiro");
    assert_eq!(ui.get_cities().row_count(), 0);
    assert_eq!(ui.get_city_name().as_str(), "Lisbon");
    assert!(!ui.get_has_forecast());
    let saved = WeatherStore::open().data;
    assert!(saved.custom_cities.is_empty());
    assert_eq!(saved.city.name, "Lisbon");
    assert!(saved.cached_city.is_none());
    assert!(saved.forecast.is_none());

    // Built-in cities stay available and do not have a removal action.
    ui.set_city_query("lisbon".into());
    ui.invoke_filter_cities();
    d.wait(100);
    assert_eq!(ui.get_cities().row_count(), 1);
    assert!(!d.shows(&ui, "remover Lisbon"));
}
