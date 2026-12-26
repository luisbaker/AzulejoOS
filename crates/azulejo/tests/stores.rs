// SPDX-License-Identifier: MIT
//! Phone numbers, emergency refusal, vCards, modem status parsing, and
//! stand-in `azulejo-modemd` socket / state-file integration tests.
use std::{fs, sync::Mutex, time::Duration};

static LANG_LOCK: Mutex<()> = Mutex::new(());

use azulejo::{
    lang,
    phone::{emergency_text, parse_network, read_contacts, same_number, Contact, Network},
    Event, Phone,
};
use serde_json::json;

#[test]
fn numbers() {
    assert!(same_number("912345678", "+351912345678") && same_number("+351 912 345 678", "912-345-678"));
    assert!(same_number("112", "112") && !same_number("112", "9112") && !same_number("12345678", "912345678"));
    assert!(!same_number("912345678", "912345679"));
}

#[test]
fn emergency_numbers_are_refused() {
    let _g = LANG_LOCK.lock().unwrap();
    lang::set("en_US.UTF-8");
    assert!(emergency_text().starts_with("Emergency calls (112, 911) don't work"), "{}", emergency_text());
    lang::set("pt_PT.UTF-8");
    assert!(emergency_text().starts_with("As chamadas de emergência (112, 911) ainda não funcionam"));
    lang::set("de");
    assert!(emergency_text().starts_with("Emergency"), "English for a language that isn't there");
    let phone = Phone::start(true);
    let (say, said) = std::sync::mpsc::channel();
    phone.listen(move |e| if let Event::Failed(why) = e { say.send(why).unwrap() });
    for n in ["112", "911", " 1 1 2 ", "11-2", "+112", "112,1", "112#", "#31#112", "115", "117", "999", "15", "17", "18"] {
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

#[test]
fn network_status_reasons() {
    let _g = LANG_LOCK.lock().unwrap();
    lang::set("en_US.UTF-8");
    // Service not running.
    let off = Network::default();
    assert_eq!(off.summary(), "service off");
    assert_eq!(off.call_problem(), "The modem service isn't running.");
    assert_eq!(off.sms_problem(), "The modem service isn't running.");
    assert!(!off.wants_pin());

    // No modem.
    let no_modem = parse_network(&json!({ "modem": { "present": false } }));
    assert_eq!(no_modem.call_problem(), "No mobile modem was found.");

    // Starting (stage or SIM not read yet).
    let starting = parse_network(&json!({ "modem": { "present": true, "stage": "starting", "radio": "on", "sim": { "state": "detected" }, "registration": "not-registered" } }));
    assert_eq!(starting.summary(), "starting");
    assert_eq!(starting.call_problem(), "The modem is starting. Wait a moment.");
    let sim_detected = parse_network(&json!({ "modem": { "present": true, "stage": "running", "radio": "on", "sim": { "state": "detected" }, "registration": "not-registered" } }));
    assert_eq!(sim_detected.call_problem(), "The modem is starting. Wait a moment.");

    // Airplane mode.
    let plane = parse_network(&json!({ "modem": { "present": true, "stage": "running", "radio": "off", "sim": { "state": "ready" }, "registration": "not-registered" } }));
    assert_eq!(plane.summary(), "aeroplane mode");
    assert_eq!(plane.call_problem(), "Aeroplane mode is on. Turn it off to make calls.");
    assert_eq!(plane.sms_problem(), "Aeroplane mode is on. Turn it off to send messages.");
    assert!(!plane.wants_pin());

    // No SIM and broken SIM.
    let absent = parse_network(&json!({ "modem": { "present": true, "radio": "on", "sim": { "state": "absent" }, "registration": "not-registered" } }));
    assert_eq!(absent.summary(), "no SIM");
    assert_eq!(absent.call_problem(), "There is no SIM in this phone.");
    let broken = parse_network(&json!({ "modem": { "present": true, "radio": "on", "sim": { "state": "error" }, "registration": "not-registered" } }));
    assert_eq!(broken.call_problem(), "The SIM can't be read.");

    // SIM wants PIN / PUK / network-locked.
    let pin = parse_network(&json!({ "modem": { "present": true, "radio": "on", "sim": { "state": "pin", "pin_tries": 3 }, "registration": "not-registered" } }));
    assert!(pin.wants_pin());
    assert_eq!(pin.summary(), "SIM wants PIN");
    assert_eq!(pin.call_problem(), "This SIM wants its PIN before it can join a network.");
    let puk = parse_network(&json!({ "modem": { "present": true, "radio": "on", "sim": { "state": "puk", "pin_tries": 0 }, "registration": "not-registered" } }));
    assert!(!puk.wants_pin());
    assert_eq!(puk.call_problem(), "This SIM is locked and needs its PUK from the operator.");
    let net_locked = parse_network(&json!({ "modem": { "present": true, "radio": "on", "sim": { "state": "network-locked" }, "registration": "not-registered" } }));
    assert_eq!(net_locked.call_problem(), "This SIM isn't accepted by this phone.");

    // Searching and denied.
    let searching = parse_network(&json!({ "modem": { "present": true, "radio": "on", "sim": { "state": "ready" }, "registration": "searching" } }));
    assert_eq!(searching.summary(), "looking for a network");
    assert_eq!(searching.call_problem(), "Looking for a mobile network.");
    let denied = parse_network(&json!({ "modem": { "present": true, "radio": "on", "sim": { "state": "ready" }, "registration": "denied" } }));
    assert_eq!(denied.summary(), "network refused");
    assert_eq!(denied.call_problem(), "The network refused this SIM.");

    // Registered on 4G, data-only SIM (no calls, no SMS).
    let data_only = parse_network(&json!({
        "modem": {
            "present": true, "stage": "running", "radio": "on", "sim": { "state": "ready" },
            "registration": "home", "network": "4G", "tech": "LTE", "operator_name": "Bouygues",
            "voice": false, "calls_by": "none", "sms": false, "audio": false
        }
    }));
    assert_eq!(data_only.summary(), "Bouygues · 4G · no calls");
    assert_eq!(data_only.call_problem(), "Connected to the network, but this SIM has no calls (data only or no voice service).");
    assert_eq!(data_only.sms_problem(), "Connected to the network, but this SIM can't send or receive messages.");
    assert!(!data_only.wants_pin());

    // Data-only SIM on slot 0 while slot 1 wants its PIN.
    let second_pin = parse_network(&json!({
        "modem": {
            "present": true, "radio": "on", "sim": { "state": "ready" }, "registration": "home",
            "network": "5G NSA", "tech": "LTE", "voice": false, "calls_by": "none", "sms": false
        },
        "sims": [
            { "sim": { "state": "ready" }, "voice": false, "sms": false },
            { "sim": { "state": "pin", "pin_tries": 3 }, "voice": false, "sms": false }
        ]
    }));
    assert!(second_pin.wants_pin());
    assert_eq!(second_pin.tech, "5G");
    assert_eq!(second_pin.call_problem(), "This SIM can't make calls. Another SIM wants its PIN.");
    assert_eq!(second_pin.sms_problem(), "This SIM can't send messages. Another SIM wants its PIN.");

    // 5G SA with voice + SMS, without call audio yet, then with call audio.
    let no_audio = parse_network(&json!({
        "modem": {
            "present": true, "radio": "on", "sim": { "state": "ready" }, "registration": "roaming",
            "network": "5G SA", "tech": "NR", "operator_name": "Rede Azul",
            "voice": true, "calls_by": "vonr", "sms": true, "audio": false
        }
    }));
    assert_eq!(no_audio.tech, "5G+");
    assert_eq!(no_audio.summary(), "Rede Azul · 5G+ (roaming)");
    assert_eq!(no_audio.call_problem(), "Calls have no sound yet.");
    assert_eq!(no_audio.sms_problem(), "");

    let ready = parse_network(&json!({
        "modem": {
            "present": true, "radio": "on", "sim": { "state": "ready" }, "registration": "home",
            "network": "5G SA", "tech": "NR", "operator_name": "Rede Azul",
            "voice": true, "calls_by": "vonr", "sms": true, "audio": true
        },
        "audio": { "available": true, "mute": false, "speaker": false }
    }));
    assert_eq!(ready.call_problem(), "");
    assert_eq!(ready.sms_problem(), "");

    // Portuguese translations work too.
    lang::set("pt_PT.UTF-8");
    assert_eq!(data_only.summary(), "Bouygues · 4G · sem chamadas");
    assert_eq!(data_only.call_problem(), "Ligado à rede, mas este SIM não tem chamadas (só dados ou sem serviço de voz).");
    assert_eq!(pin.call_problem(), "Este SIM pede o PIN antes de se ligar à rede.");
    assert_eq!(off.call_problem(), "O serviço do modem não está a correr.");
    lang::set("en_US.UTF-8");
}

#[test]
fn modemd_state_file() {
    let _g = LANG_LOCK.lock().unwrap();
    lang::set("en_US.UTF-8");
    let tmp = tempfile::tempdir().unwrap();
    let run = tmp.path().join("run");
    let data = tmp.path().join("data");
    fs::create_dir_all(&run).unwrap();
    let state_file = run.join("state.json");
    fs::write(&state_file, json!({
        "modem": {
            "present": true, "stage": "running", "radio": "on", "sim": { "state": "ready" },
            "registration": "home", "network": "4G", "tech": "LTE", "operator_name": "Rede Azul",
            "voice": false, "calls_by": "none", "sms": false
        }
    }).to_string()).unwrap();

    let phone = Phone::connect(run.clone(), data);
    // Initial synchronous read already populated network().
    let n = phone.network();
    assert!(n.service && n.modem && !n.voice);
    assert_eq!(n.summary(), "Rede Azul · 4G · no calls");
    assert!(phone.log().is_empty() && phone.conversations().is_empty());

    // Update state.json to SIM PIN, then remove it (service stopped).
    fs::write(&state_file, json!({
        "modem": { "present": true, "radio": "on", "sim": { "state": "pin", "pin_tries": 2 }, "registration": "not-registered" }
    }).to_string()).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(4);
    while !phone.network().wants_pin() {
        assert!(std::time::Instant::now() < deadline, "state.json update not seen");
        std::thread::sleep(Duration::from_millis(50));
    }
    fs::remove_file(&state_file).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(4);
    while phone.network().service {
        assert!(std::time::Instant::now() < deadline, "offline state not seen");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(unix)]
#[test]
fn modemd_socket_calls_and_sms() {
    use std::{
        io::{BufRead, BufReader, Write},
        os::unix::net::UnixListener,
        sync::Arc,
    };

    let _g = LANG_LOCK.lock().unwrap();
    lang::set("en_US.UTF-8");
    let tmp = tempfile::tempdir().unwrap();
    let run = tmp.path().join("run");
    let data = tmp.path().join("data");
    fs::create_dir_all(&run).unwrap();
    let book = data.join("contacts/default");
    fs::create_dir_all(&book).unwrap();
    fs::write(book.join("a.vcf"), "BEGIN:VCARD\nFN:Zé Silva\nTEL:+351 912 345 678\nEND:VCARD\n").unwrap();

    let listener = UnixListener::bind(run.join("socket")).unwrap();
    let seen_actions: Arc<Mutex<Vec<serde_json::Value>>> = Default::default();
    let subscriber: Arc<Mutex<Option<std::os::unix::net::UnixStream>>> = Default::default();
    let base_modem = json!({
        "present": true, "stage": "running", "radio": "on", "sim": { "state": "ready" },
        "registration": "home", "network": "5G NSA", "tech": "LTE", "operator_name": "Rede Azul",
        "voice": true, "calls_by": "volte", "sms": true, "audio": false
    });
    let initial_status = json!({
        "modem": base_modem,
        "sims": [base_modem],
        "main": 0,
        "data": { "on": true, "abroad": false, "sim": 0 },
        "calls": [],
        "sms": { "received": ["sit:000001"] },
        "audio": { "available": false, "running": false, "mute": false, "speaker": false, "speaker_available": false, "error": "Calls have no sound yet" }
    });

    let server_actions = seen_actions.clone();
    let server_sub = subscriber.clone();
    let init_clone = initial_status.clone();
    let _server = std::thread::spawn(move || {
        for mut client in listener.incoming().flatten() {
            let mut line = String::new();
            if BufReader::new(&client).read_line(&mut line).unwrap_or(0) == 0 { continue }
            let Ok(req) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
            let action = req["action"].as_str().unwrap_or("").to_string();
            server_actions.lock().unwrap().push(req.clone());
            match action.as_str() {
                "subscribe" => {
                    let _ = writeln!(client, r#"{{"ok":true,"result":{{"subscribed":true}}}}"#);
                    let _ = writeln!(client, "{}", json!({ "event": "status", "status": init_clone }));
                    *server_sub.lock().unwrap() = Some(client);
                }
                "sms-list" => {
                    let _ = writeln!(client, "{}", json!({
                        "ok": true,
                        "result": [{
                            "id": "sit:000001", "number": "+351912345678", "sim": 0, "state": "received",
                            "text": "Olá do modem", "timestamp": "2026-12-25T10:20:30+00:00", "data": ""
                        }]
                    }));
                }
                "sms-delete" | "delete-call" | "accept" | "hangup" | "dtmf" => {
                    let _ = writeln!(client, r#"{{"ok":true,"result":{{}}}}"#);
                }
                "dial" => {
                    let _ = writeln!(client, "{}", json!({ "ok": true, "result": { "call": "c1", "number": req["number"] } }));
                }
                "audio" => {
                    let _ = writeln!(client, r#"{{"ok":false,"error":"Calls have no sound yet"}}"#);
                }
                "sms-send" => {
                    let rid = req["request_id"].as_str().unwrap_or("");
                    assert_eq!(rid.len(), 32);
                    assert!(rid.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
                    if req["text"] == "fail-me" {
                        let _ = writeln!(client, r#"{{"ok":true,"result":{{"state":"failed","error":"The carrier rejected this message","completed":0}}}}"#);
                    } else {
                        let _ = writeln!(client, r#"{{"ok":true,"result":{{"state":"sent","error":"","completed":1}}}}"#);
                    }
                }
                _ => {
                    let _ = writeln!(client, r#"{{"ok":false,"error":"Unsupported phone action"}}"#);
                }
            }
        }
    });

    let (tx, rx) = std::sync::mpsc::channel();
    let phone = Phone::connect(run, data);
    phone.listen(move |e| { let _ = tx.send(e); });

    let wait_for = |what: &str, f: &dyn Fn() -> bool| {
        let end = std::time::Instant::now() + Duration::from_secs(5);
        while !f() {
            assert!(std::time::Instant::now() < end, "timed out waiting for: {what}");
            std::thread::sleep(Duration::from_millis(25));
        }
    };

    // Initial subscribe status arrives and ingests the incoming SMS, then deletes it from modemd.
    wait_for("subscribed network", &|| phone.network().tech == "5G" && phone.network().voice);
    wait_for("ingested sms", &|| phone.conversations().first().is_some_and(|c| c.unread == 1 && !c.body.is_empty()));
    let convs = phone.conversations();
    assert_eq!((convs[0].name.as_str(), convs[0].body.as_str(), convs[0].unread), ("Zé Silva", "Olá do modem", 1));
    wait_for("sms-delete sent", &|| seen_actions.lock().unwrap().iter().any(|a| a["action"] == "sms-delete" && a["id"] == "sit:000001"));
    phone.mark_read(convs[0].id);
    assert_eq!(phone.conversations()[0].unread, 0);

    // Emergency calls and texts are refused locally and never touch the socket.
    assert!(!phone.dial("112"));
    assert!(!phone.send_text("911", "help"));
    assert!(!seen_actions.lock().unwrap().iter().any(|a| a["number"] == "112" || a["number"] == "911"));

    // Reply via sms-send (32-hex request_id verified on server) -> transitions to "sent".
    assert!(phone.reply(convs[0].id, "Recebido!"));
    wait_for("reply sent", &|| phone.thread(convs[0].id).last().is_some_and(|m| m.body == "Recebido!" && m.state == "sent"));

    // A rejected SMS records state "failed" and emits Event::Failed.
    assert!(phone.reply(convs[0].id, "fail-me"));
    wait_for("reply failed", &|| phone.thread(convs[0].id).last().is_some_and(|m| m.body == "fail-me" && m.state == "failed"));

    // Push an incoming call -> accept -> active -> dtmf -> audio -> hangup -> terminated -> logged & delete-call.
    let push_calls = |calls: serde_json::Value| {
        let mut s = initial_status.clone();
        s["sms"] = json!({ "received": [] });
        s["calls"] = calls;
        let mut guard = subscriber.lock().unwrap();
        let sub = guard.as_mut().unwrap();
        writeln!(sub, "{}", json!({ "event": "status", "status": s })).unwrap();
    };
    push_calls(json!([{ "id": "call-1", "number": "+351912345678", "direction": "incoming", "state": "ringing-in", "sim": 0, "since": 1735123456, "reason": "" }]));
    wait_for("incoming call", &|| phone.calls().len() == 1 && phone.calls()[0].ringing() && phone.calls()[0].name == "Zé Silva");
    phone.answer("call-1");
    wait_for("accept sent", &|| seen_actions.lock().unwrap().iter().any(|a| a["action"] == "accept" && a["id"] == "call-1"));
    push_calls(json!([{ "id": "call-1", "number": "+351912345678", "direction": "incoming", "state": "active", "sim": 0, "since": 1735123460, "reason": "" }]));
    wait_for("active call", &|| phone.calls().first().is_some_and(|c| c.state == "active" && c.answered_ms == 1735123460000));
    phone.tones("call-1", "5#");
    phone.set_muted(true);
    phone.hangup("call-1");
    wait_for("dtmf and hangup", &|| {
        let a = seen_actions.lock().unwrap();
        a.iter().any(|x| x["action"] == "dtmf" && x["keys"] == "5#")
            && a.iter().any(|x| x["action"] == "hangup" && x["id"] == "call-1")
    });
    push_calls(json!([{ "id": "call-1", "number": "+351912345678", "direction": "incoming", "state": "terminated", "sim": 0, "since": 1735123490, "reason": "terminated" }]));
    wait_for("call logged and deleted", &|| {
        phone.calls().is_empty()
            && phone.log().first().is_some_and(|l| l.name == "Zé Silva" && l.incoming && l.outcome == "answered")
            && seen_actions.lock().unwrap().iter().any(|x| x["action"] == "delete-call" && x["id"] == "call-1")
    });

    // Audio failure was reported to the listener.
    let mut failed = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        if let Event::Failed(msg) = ev { failed.push(msg) }
    }
    assert!(failed.iter().any(|m| m == "Calls have no sound yet"), "{failed:?}");
    assert!(failed.iter().any(|m| m == "The carrier rejected this message"), "{failed:?}");
}
