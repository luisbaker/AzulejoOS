// SPDX-License-Identifier: MIT
use azulejo::{contacts, paths, phone};
use slint::{ComponentHandle, Model};

#[test]
fn edit_search_delete_and_restore() {
    let home = tempfile::tempdir().unwrap();
    let d = azulejo::testing::start(home.path());
    azulejo::lang::set("en");
    let ui = azulejo_contactos::open().unwrap();
    ui.show().unwrap();
    d.wait(500);
    assert_eq!(ui.get_people().row_count(), 0);

    ui.invoke_open(-1);
    ui.set_full_name("Ana, Luz".into());
    ui.set_number("invalid".into());
    ui.invoke_save();
    assert!(!ui.get_number_error().is_empty());
    assert!(contacts::list().is_empty());

    ui.set_number("0 00".into());
    ui.invoke_save();
    assert_eq!(phone::read_contacts(&paths::data().join("contacts"))[0].name, "Ana, Luz");
    ui.invoke_open(0);
    ui.set_full_name("Beatriz".into());
    ui.invoke_save();
    assert_eq!(ui.get_people().row_count(), 1);
    ui.set_query("ana".into());
    ui.invoke_filter();
    assert_eq!(ui.get_people().row_count(), 0);
    ui.set_query("000".into());
    ui.invoke_filter();
    assert_eq!(ui.get_people().row_count(), 1);
    ui.invoke_open(0);
    ui.invoke_remove();
    assert!(contacts::list().is_empty());
    ui.global::<azulejo_contactos::App>().invoke_acted();
    assert_eq!(contacts::list()[0].contact().name, "Beatriz");
    d.wait(500);
    d.shot("contacts");
    ui.hide().unwrap();

    let imported = paths::data().join("contacts/external/people.vcf");
    let text = "BEGIN:VCARD\nFN:Ana\nTEL:00\nTEL:000\nEND:VCARD\n";
    paths::write_atomic(&imported, text).unwrap();
    let cards = contacts::list();
    assert_eq!(cards.len(), 3);
    assert!(cards[0].update("Test", "00").is_err());
    assert!(cards[1].remove().is_err());
    assert_eq!(std::fs::read_to_string(imported).unwrap(), text);
    assert!(!contacts::valid_name("a\nTEL:test"));
    assert!(!contacts::valid_number("0\nFN:test"));
}
