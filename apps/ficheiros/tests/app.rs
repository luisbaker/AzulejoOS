// SPDX-License-Identifier: MIT
use std::fs;

use azulejo::{paths, testing::Driver};
use slint::ComponentHandle;

#[test]
fn files() {
    let home = tempfile::tempdir().unwrap();
    let d = azulejo::testing::start(home.path());
    // Stands for a phone's storage, the same on every computer.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let df = home.path().join("df");
        fs::write(&df, "#!/bin/sh\necho; echo 115000000000 98000000000\n").unwrap();
        fs::set_permissions(&df, fs::Permissions::from_mode(0o755)).unwrap();
        std::env::set_var("AZULEJO_DF", df);
    }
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
    let docs = paths::home().join("Documents");
    fs::create_dir_all(docs.join("Trip/Tickets")).unwrap();
    fs::write(docs.join("Trip/Tickets/train.pdf"), vec![1; 84_000]).unwrap();
    fs::write(docs.join("Trip/plan.txt"), "Day 1\nTo the river, then lunch.").unwrap();
    fs::write(docs.join("letter.odt"), vec![0; 21_300]).unwrap();
    fs::write(docs.join("shopping.txt"), "Milk\nBread").unwrap();
    fs::write(docs.join(".hidden"), "").unwrap();
    let ui = azulejo_ficheiros::open().unwrap();
    ui.show().unwrap();
    d.wait(500);
    let shot = |n: &str| d.shot(&format!("ficheiros-{language}-{theme}-{n}"));
    let (documents, delete, new_folder) = (t("Documents", "Documentos"), t("delete", "apagar"), t("new folder", "nova pasta"));
    for own in [documents, t("Downloads", "Transferências"), t("Pictures", "Imagens")] { assert!(d.shows(&ui, own), "{own}") }
    #[cfg(unix)]
    assert_eq!(ui.get_storage(), t("98.0 GB free of 115.0 GB", "98,0 GB livres de 115,0 GB"));
    shot("1-phone");

    // The phone's own folders stay.
    d.hold(&ui, documents);
    assert!(ui.get_choosing() && ui.get_chosen() == 0 && d.shows(&ui, t("This folder belongs to the phone", "Esta pasta pertence ao telemóvel")));
    d.back();

    // In, and a text.
    d.tap(&ui, documents);
    assert!(d.shows(&ui, "Trip") && d.shows(&ui, "letter.odt") && !d.shows(&ui, ".hidden"));
    shot("2-folder");
    d.tap(&ui, "shopping.txt");
    assert_eq!((ui.get_name().as_str(), ui.get_text().as_str()), ("shopping.txt", "Milk\nBread"));
    shot("3-text");
    d.back();
    d.tap(&ui, "letter.odt");
    assert!(d.shows(&ui, t("No app on this phone opens this kind of file.", "Nenhuma aplicação deste telemóvel abre este tipo de ficheiro.")));
    shot("4-details");
    d.back();

    // A new folder; its name must be free.
    d.tap(&ui, new_folder);
    d.wait(60);
    d.keys("Trip");
    d.tap(&ui, t("save", "guardar"));
    assert!(ui.get_typed_error().contains(t("already", "Já há")), "{:?} {:?}", ui.get_typed(), ui.get_typed_error());
    shot("5-name");
    d.keys(" 2");
    d.tap(&ui, t("save", "guardar"));
    assert!(docs.join("Trip 2").is_dir() && d.shows(&ui, "Trip 2"));

    // Several are chosen by holding one; copies go where the bar is touched.
    d.hold(&ui, "shopping.txt");
    d.tap(&ui, "letter.odt");
    assert_eq!(ui.get_chosen(), 2);
    shot("6-chosen");
    d.tap(&ui, t("copy", "copiar"));
    assert!(!d.shows(&ui, "letter.odt"), "only folders, to put them in");
    d.tap(&ui, "Trip 2");
    shot("7-put");
    d.tap(&ui, t("put here", "pôr aqui"));
    d.until("the copies are there", || !ui.get_busy() && d.shows(&ui, "letter.odt"));
    assert!(docs.join("Trip 2/letter.odt").exists() && docs.join("letter.odt").exists());

    // Moved up along the way at the top.
    d.hold(&ui, "letter.odt");
    d.tap(&ui, t("move", "mover"));
    d.tap(&ui, &format!("{} {documents}", t("Go to", "Ir para")));
    d.tap(&ui, t("put here", "pôr aqui"));
    d.until("the move ends", || !ui.get_busy());
    assert!(docs.join("letter (2).odt").exists() && !docs.join("Trip 2/letter.odt").exists(), "beside the one with its name");

    // Another name.
    d.hold(&ui, "letter (2).odt");
    d.tap(&ui, t("More", "Mais"));
    shot("8-menu");
    d.tap(&ui, t("rename", "mudar o nome"));
    d.wait(60);
    ui.set_typed("reply.odt".into());
    d.tap(&ui, t("save", "guardar"));
    assert!(docs.join("reply.odt").exists() && !docs.join("letter (2).odt").exists());

    // Deleting asks; Back is a no.
    d.hold(&ui, "Trip 2");
    d.tap(&ui, delete);
    shot("9-delete");
    d.back();
    assert!(docs.join("Trip 2").exists() && ui.get_chosen() == 1);
    d.tap(&ui, delete);
    let yes = d.all(&ui, delete);
    let yes = yes.last().unwrap();
    d.touch(yes.absolute_position().x + 20., yes.absolute_position().y + 20.);
    d.until("the folder is gone", || !ui.get_busy() && !docs.join("Trip 2").exists());

    // The largest first, and still after closing.
    d.tap(&ui, t("More", "Mais"));
    d.tap(&ui, t("sort by size", "ordenar por tamanho"));
    assert!(d.place(&ui, "letter.odt").1 < d.place(&ui, "shopping.txt").1 && d.place(&ui, "Trip").1 < d.place(&ui, "letter.odt").1);

    // The search is in the folders below too.
    d.tap(&ui, t("search", "procurar"));
    d.wait(60);
    d.keys("TRAIN");
    d.until("it is found", || d.shows(&ui, "train.pdf"));
    shot("10-search");
    d.tap(&ui, "train.pdf");
    assert_eq!(ui.get_name(), "train.pdf");
    d.back();
    assert!(d.shows(&ui, "train.pdf"), "Back to what was found");
    d.back();
    assert!(d.shows(&ui, "shopping.txt"));
    d.back();
    assert_eq!(ui.global::<azulejo_ficheiros::App>().get_page(), 0);
    drop(ui);
    let ui = azulejo_ficheiros::open().unwrap();
    assert_eq!(ui.get_sort(), "size");
    assert!(azulejo::Storage::open("azulejo.ficheiros").set("sort", "name"));
}
