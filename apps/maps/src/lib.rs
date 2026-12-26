// SPDX-License-Identifier: MIT
//! AzulejoOS Maps: privacy-first OpenStreetMap app with offline tile caching,
//! saved places, search, turn-by-turn directions, and consent-only location.

pub mod geo;
pub mod model;
pub mod tiles;

use std::{
    cell::RefCell,
    collections::HashSet,
    rc::Rc,
    sync::{Arc, Mutex},
};

use azulejo::{
    position::{self, Position, Watch},
    tr, Tile,
};
use slint::ComponentHandle;

use crate::geo::{
    format_coords, format_distance_km, format_duration_secs, lat_lon_to_frac_tile,
    project_normalized, scale_bar_label, Coord, TileCoord,
};
use crate::model::{
    compute_route_with, fetch_nominatim, fetch_osrm_route, search_local, LocationOutcome,
    MapsState, Place, Route, TravelMode, APP_ID,
};
use crate::tiles::{compose_viewport, TileMemoryCache};

slint::include_modules!();

const CANVAS_W: f64 = 448.0;
const CANVAS_H: f64 = 320.0;
const CANVAS_W_U32: u32 = 448;
const CANVAS_H_U32: u32 = 320;

fn allow_network() -> bool {
    !azulejo::simulated() && std::env::var("AZULEJO_OFFLINE").as_deref() != Ok("1")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PendingDialog {
    None,
    LocationConsent,
    ClearCache,
}

#[derive(Default)]
struct AsyncInbox {
    search: Option<(u64, Result<Vec<Place>, String>)>,
    route: Option<(u64, bool, Result<Route, String>)>,
}

struct Controller {
    state: MapsState,
    tile: Tile,
    visible_places: Vec<Place>,
    pending: PendingDialog,
    /// While it looks where the phone is. The chip rests when it is gone.
    watch: Option<Watch>,
    here: Option<Position>,
    /// The map goes there with the first place found after asking.
    follow: bool,
    /// In-memory cache of decoded PNG tiles for fast viewport compositing.
    tile_cache: TileMemoryCache,
    /// Tiles currently being downloaded on background threads.
    in_flight_tiles: Arc<Mutex<HashSet<TileCoord>>>,
    /// Mailbox for async search and routing worker threads.
    inbox: Arc<Mutex<AsyncInbox>>,
    search_seq: u64,
    route_seq: u64,
}

impl Controller {
    fn new() -> Self {
        let state = MapsState::open();
        let visible_places = search_local("", &state.saved_places);
        Self {
            state,
            tile: Tile::new(APP_ID),
            visible_places,
            pending: PendingDialog::None,
            watch: None,
            here: None,
            follow: false,
            tile_cache: TileMemoryCache::new(),
            in_flight_tiles: Arc::new(Mutex::new(HashSet::new())),
            inbox: Arc::new(Mutex::new(AsyncInbox::default())),
            search_seq: 0,
            route_seq: 0,
        }
    }

    /// Starts looking, or goes back to where the phone already is.
    fn locate(&mut self, ui: &MainWindow) {
        self.follow = true;
        if self.watch.is_none() {
            let weak = ui.as_weak();
            self.watch = position::watch(move |p| {
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    ui.invoke_located(
                        p.at.is_some(),
                        p.at.map_or(0., |a| a.latitude) as f32,
                        p.at.map_or(0., |a| a.longitude) as f32,
                        p.at.map_or(0., |a| a.accuracy) as f32,
                    )
                });
            });
        }
        let say = match (&self.watch, self.here) {
            (None, _) => tr("This phone can't find where it is."),
            (_, None) => tr("Looking for satellites. Outside it is faster."),
            (_, Some(_)) => return self.found(ui),
        };
        ui.global::<App>().invoke_say(say.into());
    }

    fn found(&mut self, ui: &MainWindow) {
        if let Some(at) = self.here.filter(|_| self.follow) {
            self.follow = false;
            self.state
                .viewport
                .center_on(at.latitude, at.longitude, Some(self.state.viewport.zoom.max(15)));
            let _ = self.state.save_viewport();
        }
        self.sync_ui(ui)
    }

    /// Composites cached OSM PNG tiles for the current viewport and queues background
    /// downloads for any uncached visible tiles when online.
    fn refresh_tiles(&mut self, ui: &MainWindow) {
        let vp = self.state.viewport;
        let tiles_dir = self.state.tiles_dir();
        let composite = compose_viewport(
            vp.center(),
            vp.zoom,
            CANVAS_W_U32,
            CANVAS_H_U32,
            &tiles_dir,
            &mut self.tile_cache,
        );

        if composite.drawn_tiles > 0 {
            ui.set_map_tiles(slint::Image::from_rgba8(composite.buffer));
            ui.set_has_tiles(true);
        } else {
            ui.set_has_tiles(false);
            ui.set_map_tiles(slint::Image::default());
        }

        if allow_network() && !composite.missing_tiles.is_empty() {
            let to_fetch: Vec<TileCoord> = {
                let mut active = self.in_flight_tiles.lock().unwrap();
                composite
                    .missing_tiles
                    .into_iter()
                    .filter(|t| active.insert(*t))
                    .collect()
            };
            if !to_fetch.is_empty() {
                let weak = ui.as_weak();
                let in_flight = self.in_flight_tiles.clone();
                std::thread::spawn(move || {
                    for tile in to_fetch {
                        let ok = crate::model::download_tile(tile, &tiles_dir).is_ok();
                        in_flight.lock().unwrap().remove(&tile);
                        if ok {
                            let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_tiles_updated());
                        }
                    }
                });
            }
        }
    }

    fn sync_ui(&mut self, ui: &MainWindow) {
        let vp = self.state.viewport;
        let center = vp.center();
        let (fx, fy) = lat_lon_to_frac_tile(center.lat, center.lon, vp.zoom);
        ui.set_zoom(vp.zoom as i32);
        ui.set_coords_label(format_coords(center).into());
        ui.set_scale_label(scale_bar_label(center.lat, vp.zoom, 64.0).into());
        ui.set_grid_offset_x((fx.fract() as f32).abs());
        ui.set_grid_offset_y((fy.fract() as f32).abs());
        ui.set_location_allowed(self.state.location_allowed);

        self.refresh_tiles(ui);

        let selected_id = self
            .state
            .selected_place
            .as_ref()
            .map(|p| p.id.as_str())
            .unwrap_or("");

        // Project visible places into normalized map markers.
        let markers = self.visible_places.iter().map(|p| {
            let (x_norm, y_norm) = project_normalized(p.coord(), center, vp.zoom, CANVAS_W, CANVAS_H);
            MapMarker {
                id: p.id.as_str().into(),
                name: p.name.as_str().into(),
                x_norm,
                y_norm,
                saved: self.state.is_saved(&p.id),
                selected: p.id == selected_id,
            }
        });
        ui.set_markers(azulejo::list(markers));

        ui.set_here(self.here.is_some());
        if let Some(at) = self.here {
            let (x, y) = project_normalized(
                Coord::new(at.latitude, at.longitude),
                center,
                vp.zoom,
                CANVAS_W,
                CANVAS_H,
            );
            ui.set_here_x(x);
            ui.set_here_y(y);
        }

        // Selected place card.
        if let Some(sel) = &self.state.selected_place {
            ui.set_selected_id(sel.id.as_str().into());
            ui.set_selected_name(sel.name.as_str().into());
            let detail = format!("{} · {}", sel.subtitle(), format_coords(sel.coord()));
            ui.set_selected_detail(detail.into());
            ui.set_selected_saved(self.state.is_saved(&sel.id));
        } else {
            ui.set_selected_id("".into());
            ui.set_selected_name("".into());
            ui.set_selected_detail("".into());
            ui.set_selected_saved(false);
        }

        // Saved places list.
        let saved_rows = self.state.saved_places.iter().map(place_to_row);
        ui.set_saved_places(azulejo::list(saved_rows));

        // Active route.
        if let Some(route) = &self.state.active_route {
            let summary = format!("{} -> {}", route.from_name, route.to_name);
            let dist = format_distance_km(route.distance_km);
            let eta = format_duration_secs(route.duration_s);
            let source = if route.offline_estimate {
                tr("offline estimate")
            } else {
                tr("OpenStreetMap route")
            };
            ui.set_route_summary(summary.into());
            ui.set_route_meta(format!("{dist} · {eta} · {source}").into());
            let steps = route.steps.iter().map(|s| {
                let detail = if s.distance_m > 0.0 {
                    format!(
                        "{} · {}",
                        format_distance_km(s.distance_m / 1000.0),
                        format_duration_secs(s.duration_s)
                    )
                } else {
                    String::new()
                };
                StepRow {
                    instruction: s.instruction.as_str().into(),
                    detail: detail.into(),
                }
            });
            ui.set_route_steps(azulejo::list(steps));
        } else {
            ui.set_route_summary("".into());
            ui.set_route_meta("".into());
            ui.set_route_steps(azulejo::list(std::iter::empty::<StepRow>()));
        }

        // Offline cache estimate & saved areas.
        let (_bbox, min_z, max_z, count, bytes) =
            self.state.current_area_estimate(CANVAS_W, CANVAS_H);
        let estimate = tr("Zoom {}–{} · {} tiles (~{})")
            .replacen("{}", &min_z.to_string(), 1)
            .replacen("{}", &max_z.to_string(), 1)
            .replacen("{}", &count.to_string(), 1)
            .replacen("{}", &azulejo::bytes(bytes), 1);
        ui.set_offline_estimate(estimate.into());

        let offline_rows = self.state.offline_areas.iter().map(|a| {
            let detail = tr("Zoom {}–{} · {} tiles")
                .replacen("{}", &a.min_zoom.to_string(), 1)
                .replacen("{}", &a.max_zoom.to_string(), 1)
                .replacen("{}", &a.tile_count.to_string(), 1);
            OfflineRow {
                id: a.id.as_str().into(),
                name: a.name.as_str().into(),
                detail: detail.into(),
                size: azulejo::bytes(a.estimated_bytes).into(),
            }
        });
        ui.set_offline_areas(azulejo::list(offline_rows));
    }

    fn update_live_tile(&self) {
        if let Some(p) = self.state.saved_places.first() {
            self.tile
                .update(self.state.saved_places.len() as u32, &p.name, &p.subtitle());
        } else if let Some(p) = &self.state.selected_place {
            self.tile.update(0, &p.name, &format_coords(p.coord()));
        } else {
            self.tile.clear();
        }
    }

    fn filter_search(&mut self, ui: &MainWindow) {
        let query = ui.get_query();
        let matches = search_local(&query, &self.state.saved_places);
        if !query.trim().is_empty() {
            self.visible_places = matches.clone();
        } else {
            self.visible_places = search_local("", &self.state.saved_places);
        }
        let rows = matches.iter().take(6).map(place_to_row);
        ui.set_search_results(azulejo::list(rows));
    }

    fn apply_search_matches(&mut self, ui: &MainWindow, matches: Vec<Place>) {
        if let Some(first) = matches.first().cloned() {
            self.visible_places = matches;
            self.state.viewport.center_on(first.lat, first.lon, Some(13));
            self.state.selected_place = Some(first);
            let _ = self.state.save_viewport();
            ui.set_query("".into());
            ui.set_search_results(azulejo::list(std::iter::empty::<PlaceRow>()));
            self.update_live_tile();
            self.sync_ui(ui);
        } else {
            ui.set_search_results(azulejo::list(std::iter::empty::<PlaceRow>()));
            ui.global::<App>().invoke_say(tr("No places found").into());
        }
    }

    fn start_route(
        &mut self,
        ui: &MainWindow,
        from: String,
        to: String,
        mode: TravelMode,
        notify_error: bool,
    ) {
        if !allow_network() {
            match self.state.compute_route(&from, &to, mode, false) {
                Ok(_) => self.sync_ui(ui),
                Err(_) if notify_error => ui
                    .global::<App>()
                    .invoke_say(tr("Couldn't find one of those places").into()),
                Err(_) => {}
            }
            return;
        }

        self.route_seq = self.route_seq.wrapping_add(1);
        let seq = self.route_seq;
        let saved = self.state.saved_places.clone();
        let inbox = self.inbox.clone();
        let weak = ui.as_weak();
        std::thread::spawn(move || {
            let res = compute_route_with(
                &from,
                &to,
                mode,
                &saved,
                fetch_nominatim,
                fetch_osrm_route,
            );
            inbox.lock().unwrap().route = Some((seq, notify_error, res));
            let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_async_ready());
        });
    }

    fn drain_async(&mut self, ui: &MainWindow) {
        let (search, route) = {
            let mut guard = self.inbox.lock().unwrap();
            (guard.search.take(), guard.route.take())
        };

        if let Some((seq, res)) = search {
            if seq == self.search_seq {
                let matches = res.unwrap_or_default();
                self.apply_search_matches(ui, matches);
            }
        }

        if let Some((seq, notify_error, res)) = route {
            if seq == self.route_seq {
                match res {
                    Ok(route) => {
                        self.state.active_route = Some(route);
                        self.sync_ui(ui);
                    }
                    Err(_) if notify_error => {
                        ui.global::<App>()
                            .invoke_say(tr("Couldn't find one of those places").into());
                    }
                    Err(_) => {}
                }
            }
        }
    }
}

fn place_to_row(p: &Place) -> PlaceRow {
    PlaceRow {
        id: p.id.as_str().into(),
        name: p.name.as_str().into(),
        detail: p.subtitle().into(),
        coords: format_coords(p.coord()).into(),
        saved: p.saved,
    }
}

pub fn open() -> Result<MainWindow, slint::PlatformError> {
    let ui = MainWindow::new()?;
    azulejo::prepare!(ui);

    let ctrl = Rc::new(RefCell::new(Controller::new()));
    ui.set_from_query("Lisboa".into());
    ctrl.borrow_mut().sync_ui(&ui);

    ui.on_tiles_updated({
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        move || {
            let ui = weak.unwrap();
            ctrl.borrow_mut().refresh_tiles(&ui);
        }
    });

    ui.on_async_ready({
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        move || {
            let ui = weak.unwrap();
            ctrl.borrow_mut().drain_async(&ui);
        }
    });

    ui.on_zoom_in({
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        move || {
            let ui = weak.unwrap();
            let mut c = ctrl.borrow_mut();
            if c.state.viewport.zoom_in() {
                let _ = c.state.save_viewport();
                c.sync_ui(&ui);
            }
        }
    });

    ui.on_zoom_out({
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        move || {
            let ui = weak.unwrap();
            let mut c = ctrl.borrow_mut();
            if c.state.viewport.zoom_out() {
                let _ = c.state.save_viewport();
                c.sync_ui(&ui);
            }
        }
    });

    ui.on_pan({
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        move |dx, dy| {
            let ui = weak.unwrap();
            let mut c = ctrl.borrow_mut();
            c.state.viewport.pan_by(dx as f64, dy as f64);
            let _ = c.state.save_viewport();
            c.sync_ui(&ui);
        }
    });

    ui.on_request_location({
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        move || {
            let ui = weak.unwrap();
            let mut c = ctrl.borrow_mut();
            match c.state.request_location() {
                LocationOutcome::NeedsConsent => {
                    c.pending = PendingDialog::LocationConsent;
                    ui.global::<App>().invoke_ask(
                        tr("Allow location access?").into(),
                        tr("Maps never checks your location without permission.").into(),
                        tr("allow").into(),
                        false,
                    );
                }
                LocationOutcome::Allowed => c.locate(&ui),
            }
        }
    });

    ui.on_located({
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        move |found, latitude, longitude, accuracy| {
            let ui = weak.unwrap();
            let mut c = ctrl.borrow_mut();
            // one that was on its way when it was turned off
            if c.watch.is_none() || !found {
                return;
            }
            c.here = Some(Position {
                latitude: latitude.into(),
                longitude: longitude.into(),
                accuracy: accuracy.into(),
                ..Default::default()
            });
            c.found(&ui)
        }
    });

    ui.on_set_location_consent({
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        move |allowed| {
            let ui = weak.unwrap();
            let mut c = ctrl.borrow_mut();
            let _ = c.state.set_location_consent(allowed);
            if !allowed {
                (c.watch, c.here) = (None, None)
            }
            c.sync_ui(&ui);
            if allowed {
                c.locate(&ui)
            } else {
                ui.global::<App>()
                    .invoke_say(tr("Location access turned off").into());
            }
        }
    });

    ui.on_filter_places({
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        move || {
            let ui = weak.unwrap();
            let mut c = ctrl.borrow_mut();
            c.filter_search(&ui);
            c.sync_ui(&ui);
        }
    });

    ui.on_search_places({
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        move || {
            let ui = weak.unwrap();
            let query = ui.get_query().to_string();
            let mut c = ctrl.borrow_mut();
            let matches = search_local(&query, &c.state.saved_places);
            if !matches.is_empty() || query.trim().is_empty() || !allow_network() {
                c.apply_search_matches(&ui, matches);
                return;
            }

            c.search_seq = c.search_seq.wrapping_add(1);
            let seq = c.search_seq;
            let inbox = c.inbox.clone();
            let weak_bg = ui.as_weak();
            std::thread::spawn(move || {
                let res = fetch_nominatim(&query);
                inbox.lock().unwrap().search = Some((seq, res));
                let _ = weak_bg.upgrade_in_event_loop(|ui| ui.invoke_async_ready());
            });
        }
    });

    ui.on_select_place({
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        move |id| {
            let ui = weak.unwrap();
            let mut c = ctrl.borrow_mut();
            let found = c
                .visible_places
                .iter()
                .chain(c.state.saved_places.iter())
                .find(|p| p.id == id.as_str())
                .cloned();
            if let Some(place) = found {
                c.state.viewport.center_on(place.lat, place.lon, Some(13));
                c.state.selected_place = Some(place);
                let _ = c.state.save_viewport();
                ui.set_query("".into());
                ui.set_search_results(azulejo::list(std::iter::empty::<PlaceRow>()));
                ui.set_tab(0);
                c.update_live_tile();
                c.sync_ui(&ui);
            }
        }
    });

    ui.on_toggle_save_selected({
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        move || {
            let ui = weak.unwrap();
            let mut c = ctrl.borrow_mut();
            let Some(place) = c.state.selected_place.clone() else {
                return;
            };
            if c.state.is_saved(&place.id) {
                if c.state.remove_saved_place(&place.id) {
                    c.update_live_tile();
                    c.sync_ui(&ui);
                    ui.global::<App>()
                        .invoke_offer(tr("Place removed").into(), tr("undo").into());
                }
            } else if c.state.save_place(place) {
                c.update_live_tile();
                c.sync_ui(&ui);
                ui.global::<App>().invoke_say(tr("Place saved").into());
            } else {
                ui.global::<App>()
                    .invoke_say(tr("The place couldn't be saved").into());
            }
        }
    });

    ui.on_route_to_selected({
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        move || {
            let ui = weak.unwrap();
            let c = ctrl.borrow();
            if let Some(sel) = &c.state.selected_place {
                ui.set_to_query(sel.name.as_str().into());
            }
            ui.set_tab(1);
        }
    });

    ui.on_select_travel_mode({
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        move |mode_idx| {
            let ui = weak.unwrap();
            ui.set_travel_mode(mode_idx);
            let from = ui.get_from_query().to_string();
            let to = ui.get_to_query().to_string();
            if !from.trim().is_empty() && !to.trim().is_empty() {
                let mut c = ctrl.borrow_mut();
                let mode = TravelMode::from_index(mode_idx);
                c.start_route(&ui, from, to, mode, false);
            }
        }
    });

    ui.on_compute_directions({
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        move || {
            let ui = weak.unwrap();
            let from = ui.get_from_query().to_string();
            let to = ui.get_to_query().to_string();
            if from.trim().is_empty() || to.trim().is_empty() {
                ui.global::<App>()
                    .invoke_say(tr("Enter both origin and destination").into());
                return;
            }
            let mode = TravelMode::from_index(ui.get_travel_mode());
            let mut c = ctrl.borrow_mut();
            c.start_route(&ui, from, to, mode, true);
        }
    });

    ui.on_remove_saved({
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        move |id| {
            let ui = weak.unwrap();
            let mut c = ctrl.borrow_mut();
            if c.state.remove_saved_place(id.as_str()) {
                c.update_live_tile();
                c.sync_ui(&ui);
                ui.global::<App>()
                    .invoke_offer(tr("Place removed").into(), tr("undo").into());
            }
        }
    });

    ui.on_save_offline_area({
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        move || {
            let ui = weak.unwrap();
            let mut c = ctrl.borrow_mut();
            let area_name = c
                .state
                .selected_place
                .as_ref()
                .map(|p| p.name.clone())
                .unwrap_or_else(|| format_coords(c.state.viewport.center()));
            match c
                .state
                .save_current_offline_area(&area_name, CANVAS_W, CANVAS_H, false)
            {
                Ok(area) => {
                    if allow_network() {
                        let tiles = crate::geo::enumerate_tiles(
                            area.bbox,
                            area.min_zoom,
                            area.max_zoom,
                            crate::model::MAX_OFFLINE_TILES_PER_SAVE,
                        );
                        let tiles_dir = c.state.tiles_dir();
                        let weak_bg = ui.as_weak();
                        std::thread::spawn(move || {
                            let mut downloaded_any = false;
                            for tile in tiles {
                                if crate::model::download_tile(tile, &tiles_dir).is_ok() {
                                    downloaded_any = true;
                                }
                            }
                            if downloaded_any {
                                let _ =
                                    weak_bg.upgrade_in_event_loop(|ui| ui.invoke_tiles_updated());
                            }
                        });
                    }
                    c.sync_ui(&ui);
                    ui.global::<App>()
                        .invoke_say(tr("Offline area saved").into());
                }
                Err(_) => {
                    ui.global::<App>()
                        .invoke_say(tr("Couldn't save the offline area").into());
                }
            }
        }
    });

    ui.on_request_clear_cache({
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        move || {
            let ui = weak.unwrap();
            ctrl.borrow_mut().pending = PendingDialog::ClearCache;
            ui.global::<App>().invoke_ask(
                tr("Clear offline map cache?").into(),
                tr("Saved offline areas and cached tiles will be removed.").into(),
                tr("clear").into(),
                true,
            );
        }
    });

    ui.global::<App>().on_acted({
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        move || {
            let ui = weak.unwrap();
            let mut c = ctrl.borrow_mut();
            if c.state.undo_remove_place() {
                c.update_live_tile();
                c.sync_ui(&ui);
            }
        }
    });

    ui.global::<App>().on_agreed({
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        move || {
            let ui = weak.unwrap();
            let mut c = ctrl.borrow_mut();
            match c.pending {
                PendingDialog::LocationConsent => {
                    c.pending = PendingDialog::None;
                    let _ = c.state.set_location_consent(true);
                    c.sync_ui(&ui);
                    c.locate(&ui)
                }
                PendingDialog::ClearCache => {
                    c.pending = PendingDialog::None;
                    if c.state.clear_offline_cache() {
                        c.tile_cache.clear();
                        c.sync_ui(&ui);
                        ui.global::<App>()
                            .invoke_say(tr("Offline cache cleared").into());
                    }
                }
                PendingDialog::None => {}
            }
        }
    });

    Ok(ui)
}
