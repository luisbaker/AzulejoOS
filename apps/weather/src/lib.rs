// SPDX-License-Identifier: MIT
//! AzulejoOS Weather app: manual city picker (zero location tracking),
//! offline-first forecast cache, °C/°F toggle, and live tile updates.

pub mod model;

use std::{
    cell::RefCell,
    rc::Rc,
    sync::{Arc, Mutex},
};

use azulejo::{tr, Tile};
use model::{
    condition_label, fetch_forecast, search_cities, short_day_label, update_tile, validate_coords,
    City, Forecast, Unit, WeatherStore,
};
use slint::ComponentHandle;

slint::include_modules!();

struct State {
    store: WeatherStore,
    tile: Tile,
    visible_cities: Vec<City>,
    offline: bool,
}

impl State {
    fn new() -> Self {
        let store = WeatherStore::open();
        let visible_cities = search_cities("", &store.data.custom_cities);
        State {
            store,
            tile: Tile::new("azulejo.weather"),
            visible_cities,
            offline: false,
        }
    }

    fn sync_cities(&mut self, ui: &MainWindow) {
        let q = ui.get_city_query();
        self.visible_cities = search_cities(q.as_str(), &self.store.data.custom_cities);
        let active_name = &self.store.data.city.name;
        let rows = self
            .visible_cities
            .iter()
            .enumerate()
            .map(|(i, c)| CityRow {
                name: c.name.as_str().into(),
                region: c.region.as_str().into(),
                coords: c.coords_label().into(),
                selected: c.name.eq_ignore_ascii_case(active_name),
                custom: self.store.data.custom_cities.contains(c),
                index: i as i32,
            });
        ui.set_cities(azulejo::list(rows));
    }

    fn sync_ui(&mut self, ui: &MainWindow) {
        let unit = self.store.data.unit;
        ui.set_city_name(self.store.data.city.name.as_str().into());
        ui.set_city_region(self.store.data.city.region.as_str().into());
        ui.set_unit_symbol(unit.symbol().into());
        ui.set_unit_toggle_label(
            match unit {
                Unit::Celsius => tr("use °F"),
                Unit::Fahrenheit => tr("use °C"),
            }
            .into(),
        );

        match &self.store.data.forecast {
            Some(f) => {
                ui.set_has_forecast(true);
                ui.set_temperature(unit.format_temp(f.temp_c).into());
                ui.set_condition(condition_label(f.code).into());
                ui.set_high_low(
                    tr("H {} · L {}")
                        .replacen("{}", &unit.format_temp(f.high_c), 1)
                        .replacen("{}", &unit.format_temp(f.low_c), 1)
                        .into(),
                );
                ui.set_feels_like(
                    tr("Feels like {}")
                        .replace("{}", &unit.format_temp(f.feels_like_c))
                        .into(),
                );
                ui.set_humidity(
                    tr("Humidity {}%")
                        .replace("{}", &f.humidity.to_string())
                        .into(),
                );
                ui.set_wind(
                    tr("Wind {} km/h")
                        .replace("{}", &(f.wind_kmh.round() as i32).to_string())
                        .into(),
                );
                let when = azulejo::when(f.updated_ms);
                ui.set_updated_label(
                    if when.is_empty() {
                        String::new()
                    } else {
                        tr("Last updated {}").replace("{}", &when)
                    }
                    .into(),
                );

                let cached_other = self
                    .store
                    .data
                    .cached_city
                    .as_deref()
                    .filter(|c| !c.eq_ignore_ascii_case(&self.store.data.city.name));
                let banner = if let Some(other) = cached_other {
                    tr("Showing saved forecast for {}").replace("{}", other)
                } else if self.offline {
                    tr("Offline · showing saved forecast")
                } else {
                    String::new()
                };
                ui.set_offline_banner(banner.into());

                let daily = f.daily.iter().map(|d| DayForecastRow {
                    day: short_day_label(&d.date).into(),
                    condition: condition_label(d.code).into(),
                    temps: format!(
                        "{} / {}",
                        unit.format_temp(d.high_c),
                        unit.format_temp(d.low_c)
                    )
                    .into(),
                    rain: if d.precip_prob > 0 {
                        format!("{}%", d.precip_prob)
                    } else {
                        String::new()
                    }
                    .into(),
                });
                ui.set_daily(azulejo::list(daily));
            }
            None => {
                ui.set_has_forecast(false);
                ui.set_temperature("--".into());
                ui.set_condition("".into());
                ui.set_high_low("".into());
                ui.set_feels_like("".into());
                ui.set_humidity("".into());
                ui.set_wind("".into());
                ui.set_updated_label("".into());
                ui.set_offline_banner(
                    if self.offline {
                        tr("Offline · showing saved forecast")
                    } else {
                        String::new()
                    }
                    .into(),
                );
                ui.set_daily(azulejo::list(Vec::<DayForecastRow>::new()));
            }
        }

        self.sync_cities(ui);
        update_tile(&self.tile, &self.store.data);
    }

    fn persist_and_sync(&mut self, ui: &MainWindow) -> bool {
        let ok = self.store.save().is_ok();
        if !ok {
            ui.global::<App>()
                .invoke_say(tr("Couldn't save weather data").into());
        }
        self.sync_ui(ui);
        ok
    }
}

pub fn open() -> Result<MainWindow, slint::PlatformError> {
    let ui = MainWindow::new()?;
    azulejo::prepare!(ui);
    let state = Rc::new(RefCell::new(State::new()));
    state.borrow_mut().sync_ui(&ui);

    ui.on_toggle_unit({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            st.store.data.unit = st.store.data.unit.toggle();
            st.persist_and_sync(&ui);
        }
    });

    ui.on_filter_cities({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            state.borrow_mut().sync_cities(&weak.unwrap());
        }
    });

    ui.on_select_city({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |index| {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            let Ok(i) = usize::try_from(index) else {
                return;
            };
            let Some(city) = st.visible_cities.get(i).cloned() else {
                return;
            };
            st.store.data.city = city;
            st.persist_and_sync(&ui);
            ui.set_tab(0);
        }
    });

    ui.on_open_custom_city({
        let weak = ui.as_weak();
        move || {
            let ui = weak.unwrap();
            ui.set_custom_name("".into());
            ui.set_custom_region("".into());
            ui.set_custom_lat("".into());
            ui.set_custom_lon("".into());
            ui.set_name_error("".into());
            ui.set_coords_error("".into());
            ui.global::<App>().set_page(1);
        }
    });

    ui.on_remove_custom_city({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |index| {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            let Ok(i) = usize::try_from(index) else {
                return;
            };
            let Some(city) = st.visible_cities.get(i).cloned() else {
                return;
            };
            let was_active = st.store.data.city == city;
            match st.store.remove_custom_city(&city) {
                Ok(true) => {
                    if was_active {
                        st.offline = false;
                    }
                    st.sync_ui(&ui);
                }
                Ok(false) => {}
                Err(_) => ui.global::<App>().invoke_say(tr("Couldn't save weather data").into()),
            }
        }
    });

    ui.on_save_custom_city({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let name = ui.get_custom_name().trim().to_string();
            if name.is_empty() {
                ui.set_name_error(tr("Enter a city name.").into());
                return;
            }
            let lat: Result<f64, _> = ui.get_custom_lat().trim().replace(',', ".").parse();
            let lon: Result<f64, _> = ui.get_custom_lon().trim().replace(',', ".").parse();
            let (Ok(lat), Ok(lon)) = (lat, lon) else {
                ui.set_coords_error(
                    tr("Enter valid coordinates (lat -90..90, lon -180..180).").into(),
                );
                return;
            };
            if !validate_coords(lat, lon) {
                ui.set_coords_error(
                    tr("Enter valid coordinates (lat -90..90, lon -180..180).").into(),
                );
                return;
            }
            let region = ui.get_custom_region().trim().to_string();
            let mut st = state.borrow_mut();
            st.store.add_custom_city(City {
                name,
                region,
                lat,
                lon,
            });
            if st.persist_and_sync(&ui) {
                ui.set_tab(0);
                ui.global::<App>().set_page(0);
            }
        }
    });

    let pending: Arc<Mutex<Option<(City, Result<Forecast, String>)>>> =
        Arc::new(Mutex::new(None));

    ui.on_forecast_ready({
        let (weak, state, pending) = (ui.as_weak(), state.clone(), pending.clone());
        move || {
            let Some((city, result)) = pending.lock().ok().and_then(|mut g| g.take()) else {
                return;
            };
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            if st.store.data.city != city {
                return;
            }
            match result {
                Ok(forecast) => {
                    st.offline = false;
                    st.store.set_forecast(city.name, forecast);
                    st.persist_and_sync(&ui);
                }
                Err(_) => {
                    st.offline = true;
                    st.sync_ui(&ui);
                    ui.global::<App>()
                        .invoke_say(tr("Couldn't reach the weather service").into());
                }
            }
        }
    });

    ui.on_refresh({
        let (weak, state, pending) = (ui.as_weak(), state.clone(), pending.clone());
        move || {
            let ui = weak.unwrap();
            let city = state.borrow().store.data.city.clone();
            ui.global::<App>()
                .invoke_say(tr("Updating forecast…").into());
            let weak_cb = weak.clone();
            let pending_cb = pending.clone();
            std::thread::spawn(move || {
                let result = fetch_forecast(&city);
                let _ = weak_cb.upgrade_in_event_loop(move |ui| {
                    if let Ok(mut slot) = pending_cb.lock() {
                        *slot = Some((city, result));
                    }
                    ui.invoke_forecast_ready();
                });
            });
        }
    });

    Ok(ui)
}
