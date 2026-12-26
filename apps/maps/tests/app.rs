// SPDX-License-Identifier: MIT
use std::fs;

use azulejo::testing::Driver;
use slint::{ComponentHandle, Model};

fn minimal_tile_png() -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, 256, 256);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        let data = vec![64u8; 256 * 256 * 3];
        writer.write_image_data(&data).unwrap();
    }
    out
}

#[test]
fn maps_search_directions_saved_offline_and_location_consent() {
    let home = tempfile::tempdir().unwrap();
    let d = azulejo::testing::start(home.path());
    std::env::set_var("AZULEJO_OFFLINE", "1");

    for (theme, settings) in [
        ("dark", "{}"),
        ("light", r#"{"light":true}"#),
        ("large", r#"{"textScale":2}"#),
    ] {
        for language in ["en", "pt"] {
            d.settings(settings);
            flow(&d, language, theme);
        }
    }
}

fn flow(d: &Driver, language: &str, theme: &str) {
    azulejo::lang::set(language);
    let ui = azulejo_maps::open().unwrap();
    ui.show().unwrap();
    d.wait(300);

    // 1. Default viewport & zoom controls.
    let initial_zoom = ui.get_zoom();
    ui.invoke_zoom_in();
    assert_eq!(ui.get_zoom(), initial_zoom + 1);
    ui.invoke_zoom_out();
    assert_eq!(ui.get_zoom(), initial_zoom);

    // 2. Search for Porto, select it, and save it to favorites.
    ui.set_query("Porto".into());
    ui.invoke_filter_places();
    assert!(ui.get_search_results().row_count() >= 1);
    ui.invoke_search_places();
    assert_eq!(ui.get_selected_name(), "Porto");
    assert!(!ui.get_selected_saved());
    ui.invoke_toggle_save_selected();
    assert!(ui.get_selected_saved());
    assert_eq!(ui.get_saved_places().row_count(), 1);
    d.wait(200);
    d.shot(&format!("maps-{language}-{theme}-map"));

    // 3. Delete saved place and undo via App.acted.
    ui.invoke_remove_saved("porto".into());
    assert_eq!(ui.get_saved_places().row_count(), 0);
    ui.global::<azulejo_maps::App>().invoke_acted();
    assert_eq!(ui.get_saved_places().row_count(), 1);

    // 4. Directions: route from Lisboa to Porto across modes.
    ui.invoke_route_to_selected();
    assert_eq!(ui.get_tab(), 1);
    assert_eq!(ui.get_to_query(), "Porto");
    ui.set_from_query("Lisboa".into());
    ui.invoke_compute_directions();
    assert!(!ui.get_route_summary().is_empty());
    assert!(ui.get_route_steps().row_count() >= 3);
    ui.invoke_select_travel_mode(1);
    assert_eq!(ui.get_travel_mode(), 1);
    d.wait(200);
    d.shot(&format!("maps-{language}-{theme}-directions"));

    // 5. Consent-first location: defaults to off; requesting asks consent first.
    ui.set_tab(0);
    ui.invoke_set_location_consent(false);
    assert!(!ui.get_location_allowed());
    ui.invoke_request_location();
    assert!(ui.global::<azulejo_maps::App>().get_asking());
    ui.global::<azulejo_maps::App>().invoke_agreed();
    assert!(ui.get_location_allowed());

    // 6. Offline tab: verify cached PNG tile rendering, save area, then clear cache.
    assert!(!ui.get_has_tiles());
    let porto_tile = azulejo_maps::geo::lat_lon_to_tile(41.1579, -8.6291, ui.get_zoom() as u8);
    let tile_path = azulejo_maps::geo::tile_cache_path(
        &azulejo::paths::app_data().join("azulejo.maps/tiles"),
        porto_tile,
    );
    fs::create_dir_all(tile_path.parent().unwrap()).unwrap();
    fs::write(&tile_path, minimal_tile_png()).unwrap();
    ui.invoke_tiles_updated();
    assert!(ui.get_has_tiles());
    let size = ui.get_map_tiles().size();
    assert_eq!((size.width, size.height), (448, 320));

    ui.set_tab(3);
    ui.invoke_save_offline_area();
    assert_eq!(ui.get_offline_areas().row_count(), 1);
    assert!(azulejo::paths::app_data()
        .join("azulejo.maps/offline.json")
        .exists());
    ui.invoke_request_clear_cache();
    ui.global::<azulejo_maps::App>().invoke_agreed();
    assert_eq!(ui.get_offline_areas().row_count(), 0);
    assert!(!ui.get_has_tiles());

    // Clean up saved place so next theme/language iteration starts clean.
    ui.invoke_remove_saved("porto".into());
    ui.invoke_set_location_consent(false);
    ui.hide().unwrap();
}
