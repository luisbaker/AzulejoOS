// SPDX-License-Identifier: MIT
use std::{collections::BTreeSet, fs, path::Path};

use azulejo::lang::{parse, pick, set};
use azulejo::tr;

#[test]
fn choosing() {
    let there = ["pt", "pt_BR", "zh"];
    let pick = |l| pick(l, there.into_iter());
    assert_eq!((pick("pt_PT.UTF-8"), pick("pt-BR"), pick("pt_BR@x"), pick("zh_TW")), (Some("pt"), Some("pt_BR"), Some("pt_BR"), Some("zh")));
    for l in ["", "C", "C.UTF-8", "POSIX", "en_US.UTF-8", "de_DE", "p"] { assert_eq!(pick(l), None, "{l}") }
}

#[test]
fn catalogs() {
    let po = "msgid \"\"\nmsgstr \"\"\n\"Language: pt\\n\"\n\n# note\nmsgid \"a \\\"b\\\"\"\nmsgstr \"c\"\n\" \\\\ d\\n\"\n\nmsgid \"empty\"\nmsgstr \"\"\n\nmsgid \"one\"\nmsgid_plural \"many\"\nmsgstr[0] \"um\"\n\"x\"\n";
    assert_eq!(parse(po), [("a \"b\"".to_string(), "c \\ d\n".to_string())]);
    set("pt_PT.UTF-8");
    assert_eq!((tr("Dec"), tr("not there")), ("dez".into(), "not there".into()));
    set("en_US.UTF-8");
    assert_eq!(tr("Dec"), "Dec");
}

/// The literal after each `start` in a source.
fn literals(source: &str, start: &str, found: &mut BTreeSet<String>) {
    for after in source.split(start).skip(1) {
        let mut end = 0;
        let b = after.as_bytes();
        while b[end] != b'"' { end += if b[end] == b'\\' { 2 } else { 1 } }
        found.insert(after[..end].replace("\\\"", "\"").replace("\\\\", "\\"));
    }
}

const REQUIRED_LANGUAGES: [&str; 9] = ["ar", "bn", "es", "fr", "hi", "id", "pt", "ru", "zh"];

/// Every text of the SDK, the built-in apps, the shell and the template has a translation
/// in all 9 non-English catalogs beside it, with the same parts to fill in.
#[test]
fn every_text_is_translated() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let apps = ["apps/phone", "apps/messages", "apps/notes", "apps/files", "apps/photos", "apps/contacts"];
    for app in ["crates/azulejo", "apps/phone", "apps/messages", "apps/notes", "apps/files", "apps/photos", "apps/contacts", "shell", "crates/cli/template"] {
        let dir = root.join(app);
        let mut texts = BTreeSet::new();
        for file in ["src", "ui"].iter().flat_map(|d| fs::read_dir(dir.join(d)).unwrap()).map(|f| f.unwrap().path()) {
            if file.ends_with("lang.rs") { continue } // its comments show how
            let Some(ext @ ("rs" | "slint")) = file.extension().and_then(|e| e.to_str()) else { continue };
            literals(&fs::read_to_string(&file).unwrap(), if ext == "rs" { "tr(\"" } else { "@tr(\"" }, &mut texts);
        }
        assert!(!texts.is_empty(), "{app}");
        let lang_dir = dir.join("lang");
        for code in REQUIRED_LANGUAGES {
            let po = lang_dir.join(format!("{code}.po"));
            assert!(po.is_file(), "missing catalog {}", po.display());
            let text = fs::read_to_string(&po).unwrap().replace("\r\n", "\n");
            let there = parse(&text);
            for t in &texts {
                if text.contains(&format!("msgid \"{t}\"\nmsgid_plural")) { continue }
                let Some((_, to)) = there.iter().find(|(id, _)| id == t) else { panic!("{} has no {t:?}", po.display()) };
                assert_eq!(t.matches("{}").count(), to.matches("{}").count(), "{t:?} in {}", po.display());
            }
        }
    }
    for app in apps {
        let m = azulejo::packages::manifest(&root.join(app)).unwrap();
        for code in REQUIRED_LANGUAGES {
            assert!(m.names.get(code).is_some_and(|v| !v.trim().is_empty()), "{app}/azulejo.json missing localized name for {code:?}");
        }
    }
}
