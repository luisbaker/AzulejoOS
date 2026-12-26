// SPDX-License-Identifier: MIT
use azulejo::paths;
use azulejo_calendar::model::Date;
use slint::{ComponentHandle, Model};

#[test]
fn calendar_create_recur_edit_occurrence_delete_and_undo() {
    let home = tempfile::tempdir().unwrap();
    let d = azulejo::testing::start(home.path());
    azulejo::lang::set("en");

    let tile_path = paths::tiles().join("azulejo.calendar.json");
    let today = Date::today();
    let next_week = today.add_days(7);

    let ui = azulejo_calendar::open().unwrap();
    ui.show().unwrap();
    d.wait(300);
    assert_eq!(ui.get_agenda().row_count(), 0);
    assert!(!tile_path.exists());

    // Create a weekly recurring event starting today.
    ui.invoke_new_event();
    ui.set_edit_title("Design Review".into());
    ui.set_edit_date(today.format().into());
    ui.set_edit_start("10:00".into());
    ui.set_edit_end("11:00".into());
    ui.set_edit_location("Studio".into());
    ui.set_edit_recurrence(2); // Weekly
    ui.invoke_save_event();
    d.wait(200);

    assert!(ui.get_agenda().row_count() >= 2, "weekly event expands across agenda");
    assert!(tile_path.exists(), "live tile updated with next event");
    let tile_json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&tile_path).unwrap()).unwrap();
    assert_eq!(tile_json["title"].as_str(), Some("Design Review"));

    // Select next week's day on the Month pivot and edit just that occurrence.
    ui.set_tab(1);
    ui.invoke_select_day(next_week.format().into());
    d.wait(100);
    assert_eq!(ui.get_day_events().row_count(), 1);
    let row = ui.get_day_events().row_data(0).unwrap();
    ui.invoke_open_event(row.id.clone(), row.date.clone());
    assert!(ui.get_editing_recurring());
    assert!(ui.get_edit_single_occurrence());
    ui.set_edit_title("Design Review (Remote)".into());
    ui.invoke_save_event();
    d.wait(150);

    // Next week's occurrence changed; today's occurrence kept the original title.
    ui.invoke_select_day(next_week.format().into());
    assert_eq!(
        ui.get_day_events().row_data(0).unwrap().title.as_str(),
        "Design Review (Remote)"
    );
    ui.invoke_select_day(today.format().into());
    assert_eq!(
        ui.get_day_events().row_data(0).unwrap().title.as_str(),
        "Design Review"
    );

    // Delete the standalone moved occurrence and undo.
    ui.invoke_select_day(next_week.format().into());
    let moved = ui.get_day_events().row_data(0).unwrap();
    ui.invoke_open_event(moved.id, moved.date);
    ui.invoke_delete_event();
    d.wait(100);
    assert_eq!(ui.get_day_events().row_count(), 0);

    ui.global::<azulejo_calendar::App>().invoke_acted();
    d.wait(100);
    assert_eq!(ui.get_day_events().row_count(), 1);
    d.shot("calendar-en-dark");
    drop(ui);

    // Reopen in Portuguese and light theme to verify persistence and localization.
    azulejo::lang::set("pt");
    d.settings(r#"{"light":true}"#);
    let ui = azulejo_calendar::open().unwrap();
    ui.show().unwrap();
    d.wait(300);
    assert!(ui.get_agenda().row_count() >= 2);
    d.shot("calendar-pt-light");
}
