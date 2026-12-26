// SPDX-License-Identifier: MIT
use std::{fs, path::Path, time::{Duration, SystemTime}};

use azulejo::{paths, pictures::Behind, testing::Driver};
use azulejo_photos::App;
use slint::ComponentHandle;

/// A made-up landscape: a sky, a sun and hills, in other colours for each `n`.
fn paint(to: &Path, n: u32, w: u32, h: u32, days: u64) {
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    let wave = |x: u32, k: f32| ((x as f32 / w as f32 * k + n as f32).sin() * 0.08 + 0.62) * h as f32;
    let tone = [[70, 130, 190], [220, 130, 80], [90, 70, 130], [130, 180, 190], [200, 170, 90]][n as usize % 5];
    image::RgbImage::from_fn(w, h, |x, y| {
        let (dx, dy) = (x as f32 - w as f32 * (0.25 + 0.1 * (n % 5) as f32), y as f32 - h as f32 * 0.3);
        image::Rgb(if (y as f32) > wave(x, 9.) + h as f32 * 0.12 { [30, 60, 40] }
            else if (y as f32) > wave(x, 5.) { [50, 90, 60] }
            else if dx.hypot(dy) < h as f32 * 0.09 { [250, 240, 200] }
            else { tone.map(|c: i32| (c + 60 * y as i32 / h as i32).min(255) as u8) })
    }).save(to).unwrap();
    fs::File::options().write(true).open(to).unwrap().set_modified(SystemTime::now() - Duration::from_secs(days * 86400 + n as u64)).unwrap();
}

#[test]
fn photos() {
    let home = tempfile::tempdir().unwrap();
    let d = azulejo::testing::start(home.path());
    for (theme, settings) in [("dark", "{}"), ("light", r#"{"light":true}"#), ("large", r#"{"textScale":2}"#)] {
        for language in ["en", "pt"] {
            d.settings(settings);
            let _ = fs::remove_dir_all(paths::home());
            flow(&d, language, theme);
        }
    }
}

fn flow(d: &Driver, language: &str, theme: &str) {
    azulejo::lang::set(language);
    let t = |en: &'static str, pt: &'static str| if language == "pt" { pt } else { en };
    let shot = |n: &str| d.shot(&format!("photos-{language}-{theme}-{n}"));
    let tile = azulejo::paths::tiles().join("azulejo.photos.json");
    let app = |ui: &azulejo_photos::MainWindow| ui.global::<App>().get_page();

    let ui = azulejo_photos::open(None).unwrap();
    ui.show().unwrap();
    d.until("it has looked", || !ui.get_searching());
    assert!(d.shows(&ui, t("No pictures yet", "Ainda não há imagens")));
    shot("1-none");
    drop(ui);

    let pictures = paths::home().join("Pictures");
    for n in 0..6 { paint(&pictures.join(format!("Trip/hill-{n}.jpg")), n, 640, 480, n as u64 / 4) }
    paint(&pictures.join("tall.jpg"), 7, 300, 640, 9);
    paint(&paths::home().join("Downloads/wide.jpg"), 8, 900, 300, 400);
    fs::write(pictures.join("broken.jpg"), "not a picture").unwrap();
    fs::File::options().write(true).open(pictures.join("broken.jpg")).unwrap().set_modified(SystemTime::now() - Duration::from_secs(20 * 86400)).unwrap();

    let ui = azulejo_photos::open(None).unwrap();
    ui.show().unwrap();
    d.until("the small copies are there", || slint::Model::iter(&ui.get_shots()).filter(|s| s.picture.size().width > 0 || s.broken).count() == 9);
    d.wait(400);
    assert!(d.shows(&ui, t("Today", "Hoje")) && d.shows(&ui, t("Yesterday", "Ontem")));
    shot("2-collection");
    d.until("the tile has pictures", || fs::read_to_string(&tile).is_ok_and(|t| t.contains("photos-tile")));
    let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(&tile).unwrap()).unwrap();
    let copies = v["pictures"].as_array().unwrap();
    assert!(copies.len() == 5 && copies.iter().all(|c| Path::new(c.as_str().unwrap()).is_file()));

    // One of them, and the next with a swipe; not past the first.
    d.tap(&ui, "hill-0.jpg");
    d.until("it is large", || ui.get_now().size().width == 640);
    assert_eq!((app(&ui), ui.get_name().as_str()), (2, "hill-0.jpg"));
    d.wait(100);
    shot("3-picture");
    d.swipe((100., 500.), (400., 500.));
    assert_eq!(ui.get_name(), "hill-0.jpg");
    d.press(400., 500.);
    d.drag((400., 500.), (250., 500.));
    shot("4-between");
    d.release(250., 500.);
    d.wait(400);
    assert_eq!(ui.get_name(), "hill-1.jpg");
    // Two taps make it larger; then a finger moves it, and it doesn't turn.
    for _ in 0..2 { d.press(240., 400.); d.wait(30); d.release(240., 400.); d.wait(30) }
    d.wait(400);
    d.swipe((400., 500.), (100., 500.));
    shot("5-larger");
    assert_eq!((ui.get_name().as_str(), ui.get_bars()), ("hill-1.jpg", true));
    for _ in 0..2 { d.press(240., 400.); d.wait(30); d.release(240., 400.); d.wait(30) }
    d.wait(400);
    d.touch(240., 400.);
    d.wait(300);
    assert!(!ui.get_bars(), "a tap leaves only the picture");
    d.touch(240., 400.);
    d.wait(300);

    // What it is, and behind the lock.
    let more = t("More", "Mais");
    d.tap(&ui, more);
    shot("6-menu");
    d.tap(&ui, t("details", "detalhes"));
    assert!(d.shows(&ui, t("Pixels, 640 × 480", "Píxeis, 640 × 480")));
    shot("7-details");
    d.back();
    assert!(Behind::Lock.stamp().is_none());
    d.tap(&ui, more);
    d.tap(&ui, t("use on the lock screen", "usar no ecrã de bloqueio"));
    d.until("the lock has it", || Behind::Lock.stamp().is_some() && !ui.get_working());
    assert!(d.shows(&ui, t("This picture is on the lock screen now", "Esta imagem está agora no ecrã de bloqueio")) && Behind::Start.stamp().is_none());
    assert!(Behind::Lock.clear());

    // Deleting asks; then the next one is there.
    let delete = t("delete", "apagar");
    d.tap(&ui, delete);
    shot("8-delete");
    d.back();
    assert!(app(&ui) == 2 && pictures.join("Trip/hill-1.jpg").exists());
    d.tap(&ui, delete);
    let yes = d.all(&ui, delete).last().unwrap().absolute_position();
    d.touch(yes.x + 20., yes.y + 20.);
    assert!(!pictures.join("Trip/hill-1.jpg").exists());
    assert_eq!(ui.get_name(), "hill-2.jpg");
    d.back();
    assert_eq!(app(&ui), 0);

    // The albums, and two chosen in one.
    d.tap(&ui, t("albums", "álbuns"));
    d.wait(300);
    shot("9-albums");
    let trip = if language == "pt" { "Trip, 5 imagens" } else { "Trip, 5 pictures" };
    d.tap(&ui, trip);
    assert!(app(&ui) == 1 && !d.shows(&ui, "tall.jpg"));
    d.hold(&ui, "hill-3.jpg");
    d.tap(&ui, "hill-5.jpg");
    assert_eq!(ui.get_chosen(), 2);
    shot("10-chosen");
    d.tap(&ui, delete);
    let yes = d.all(&ui, delete).last().unwrap().absolute_position();
    d.touch(yes.x + 20., yes.y + 20.);
    assert!(!ui.get_choosing() && !pictures.join("Trip/hill-5.jpg").exists() && !d.shows(&ui, "hill-3.jpg") && d.shows(&ui, "hill-4.jpg"));
    d.back();
    assert_eq!(app(&ui), 0);
    drop(ui);

    // Opened by another app with one picture, and one that is broken.
    let ui = azulejo_photos::open(Some(pictures.join("broken.jpg").to_string_lossy().into())).unwrap();
    ui.show().unwrap();
    d.until("it is known to be broken", || !ui.get_trouble().is_empty());
    assert_eq!(app(&ui), 2);
    shot("11-broken");
    let quit = std::rc::Rc::new(std::cell::Cell::new(false));
    let q = quit.clone();
    ui.global::<App>().on_quit(move || q.set(true));
    d.back();
    assert!(quit.get(), "Back is the app it came from");
}
