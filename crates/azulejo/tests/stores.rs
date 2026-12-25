// SPDX-License-Identifier: MIT
//! Reading what the phone's agent wrote. The tables have only the columns
//! that are read here, and those a row can't do without.
use std::fs;

use azulejo::{paths, lang, phone::{emergency_text, read_contacts, same_number, Contact}, Event, Phone};

#[test]
fn numbers() {
    assert!(same_number("912345678", "+351912345678") && same_number("+351 912 345 678", "912-345-678"));
    assert!(same_number("112", "112") && !same_number("112", "9112") && !same_number("12345678", "912345678"));
    assert!(!same_number("912345678", "912345679"));
}

#[test]
fn emergency_numbers_are_refused() {
    assert!(emergency_text().starts_with("Emergency calls (112, 911) don't work"), "{}", emergency_text());
    lang::set("pt_PT.UTF-8");
    assert!(emergency_text().starts_with("As chamadas de emergência (112, 911) ainda não funcionam"));
    lang::set("de");
    assert!(emergency_text().starts_with("Emergency"), "English for a language that isn't there");
    let phone = Phone::start(true);
    let (say, said) = std::sync::mpsc::channel();
    phone.listen(move |e| if let Event::Failed(why) = e { say.send(why).unwrap() });
    for n in ["112", "911", " 1 1 2 ", "11-2", "+112", "112,1", "112#", "#31#112", "115", "117", "999"] {
        assert!(!phone.dial(n), "{n}");
        assert_eq!(said.try_recv().as_deref(), Ok(emergency_text().as_str()), "{n} is refused aloud");
        assert!(!phone.send_text(n, "ajuda"), "{n}");
        assert_eq!(said.try_recv().as_deref(), Ok(emergency_text().as_str()));
    }
    assert!(phone.calls().is_empty() && phone.conversations().len() == 2);
    for n in ["1120", "9112", "912345112", "+351112345678", "*#06#"] { assert!(phone.dial(n), "{n}") }
    assert!(said.try_recv().is_err());
}

#[test]
fn vcards() {
    let tmp = tempfile::tempdir().unwrap();
    let book = tmp.path().join("default");
    fs::create_dir(&book).unwrap();
    fs::write(book.join("a.vcf"), "BEGIN:VCARD\r\nFN:Zé Silva\\, Lda\r\nitem1.TEL;TYPE=cell:+351 912 345 678\r\nEND:VCARD\r\n").unwrap();
    // A folded line, a tel: address, two numbers, and one card without a name.
    fs::write(book.join("b.vcf"), "BEGIN:VCARD\nFN;CHARSET=UTF-8:Ana Ma\n ria\nTEL;VALUE=uri:tel:+351911111111\nTEL:211111111\nEND:VCARD\n").unwrap();
    fs::write(book.join("c.vcf"), "BEGIN:VCARD\nTEL:300\nEMAIL:x@example.org\nEND:VCARD\nBEGIN:VCARD\nFN:Rui\nTEL:301\nEND:VCARD\n").unwrap();
    fs::write(book.join("d.txt"), "FN:Não\nTEL:1\n").unwrap();
    let row = |name: &str, number: &str| Contact { name: name.into(), number: number.into() };
    assert_eq!(read_contacts(tmp.path()), [
        row("300", "300"), row("Ana Maria", "+351911111111"), row("Ana Maria", "211111111"), row("Rui", "301"), row("Zé Silva, Lda", "+351 912 345 678"),
    ]);
    assert!(read_contacts(&tmp.path().join("none")).is_empty());
}

/// The only test here that moves the phone's folders.
#[test]
fn stores() {
    let tmp = tempfile::tempdir().unwrap();
    std::env::set_var("XDG_DATA_HOME", tmp.path());
    let phone = Phone::start(false);
    assert!(phone.log().is_empty() && phone.conversations().is_empty(), "no stores yet");

    let (book, dir) = (tmp.path().join("contacts/default"), paths::data().join("omatel"));
    fs::create_dir_all(&book).unwrap();
    fs::create_dir_all(&dir).unwrap();
    fs::write(book.join("a.vcf"), "BEGIN:VCARD\nFN:Zé Silva\nTEL:+351 912 345 678\nEND:VCARD\n").unwrap();
    rusqlite::Connection::open(dir.join("calls.db")).unwrap().execute_batch("
        CREATE TABLE calls (id INTEGER PRIMARY KEY, number TEXT NOT NULL, raw_number TEXT NOT NULL, direction TEXT NOT NULL,
            outcome TEXT NOT NULL, started_at INTEGER NOT NULL);
        INSERT INTO calls (number, raw_number, direction, outcome, started_at) VALUES
            ('+351912345678', '912345678', 'in', 'missed', 5), ('300', '300', 'out', 'answered', 9);").unwrap();
    rusqlite::Connection::open(dir.join("messages.db")).unwrap().execute_batch("
        CREATE TABLE conversations (id INTEGER PRIMARY KEY, address TEXT NOT NULL, title TEXT NOT NULL DEFAULT '',
            archived INTEGER NOT NULL DEFAULT 0, last_at INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL);
        CREATE TABLE participants (id INTEGER PRIMARY KEY, conversation_id INTEGER NOT NULL, number TEXT NOT NULL, raw_number TEXT NOT NULL);
        CREATE TABLE messages (id INTEGER PRIMARY KEY, conversation_id INTEGER NOT NULL, direction TEXT NOT NULL,
            body TEXT NOT NULL DEFAULT '', at INTEGER NOT NULL, state TEXT NOT NULL, read INTEGER NOT NULL DEFAULT 0);
        INSERT INTO conversations (id, address, title, archived, last_at, created_at) VALUES
            (1, '+351912345678', '', 0, 9, 1), (2, 'g', 'Família', 0, 7, 1), (3, 'x', '', 1, 8, 1), (4, 'y', '', 0, 0, 1);
        INSERT INTO participants (conversation_id, number, raw_number) VALUES
            (1, '+351912345678', '912345678'), (2, '300', '300'), (2, '301', '301');
        INSERT INTO messages (conversation_id, direction, body, at, state, read) VALUES
            (1, 'out', 'bom dia', 8, 'sent', 1), (1, 'in', 'olá', 9, 'received', 0), (2, 'in', 'jantar?', 7, 'received', 1);").unwrap();

    // A new process would read the contacts now; this one read none before.
    let phone = Phone::start(false);
    let log = phone.log();
    assert_eq!(log.iter().map(|r| (r.name.as_str(), r.incoming, r.outcome.as_str(), r.at)).collect::<Vec<_>>(),
        [("", false, "answered", 9), ("Zé Silva", true, "missed", 5)]);
    let all = phone.conversations();
    assert_eq!(all.iter().map(|c| (c.id, c.name.as_str(), c.body.as_str(), c.people, c.unread)).collect::<Vec<_>>(),
        [(1, "Zé Silva", "olá", 1, 1), (2, "Família", "jantar?", 2, 0)], "no archived or empty ones");
    let thread = phone.thread(1);
    assert_eq!(thread.iter().map(|m| (m.outgoing, m.body.as_str(), m.state.as_str())).collect::<Vec<_>>(),
        [(true, "bom dia", "sent"), (false, "olá", "received")]);
    assert!(phone.thread(99).is_empty());
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 2, "read only: no journal left beside the stores");
}
