// SPDX-License-Identifier: MIT
//! The phone's language. Texts are written in English, and `lang/*.po` files
//! translate them: the app's own, then the SDK's.

use std::{collections::HashMap, env, sync::{LazyLock, RwLock}};

type Catalog = HashMap<String, String>;

struct Chosen { locale: String, app: &'static [(&'static str, &'static str)], texts: Catalog }

static CHOSEN: LazyLock<RwLock<Chosen>> = LazyLock::new(|| {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|v| env::var(v).ok().filter(|l| !l.is_empty())).unwrap_or_default();
    RwLock::new(Chosen { texts: texts(&locale, &[]), locale, app: &[] })
});
const SDK: &[(&str, &str)] = &[
    ("ar", include_str!("../lang/ar.po")),
    ("bn", include_str!("../lang/bn.po")),
    ("es", include_str!("../lang/es.po")),
    ("fr", include_str!("../lang/fr.po")),
    ("hi", include_str!("../lang/hi.po")),
    ("id", include_str!("../lang/id.po")),
    ("pt", include_str!("../lang/pt.po")),
    ("ru", include_str!("../lang/ru.po")),
    ("zh", include_str!("../lang/zh.po")),
];

/// "pt_PT.UTF-8" is "pt_PT", or else any "pt". Nothing for English and for
/// languages that aren't there.
pub fn pick<'a>(locale: &str, there: impl Iterator<Item = &'a str> + Clone) -> Option<&'a str> {
    let whole = locale.split(['.', '@']).next().unwrap_or("").replace('-', "_");
    let language = whole.split('_').next().unwrap_or("");
    there.clone().find(|l| l.replace('-', "_") == whole).or_else(|| there.clone().find(|l| *l == language))
}

fn texts(locale: &str, app: &[(&str, &str)]) -> Catalog {
    let mut all = Catalog::new();
    for catalogs in [SDK, app] {
        if let Some(l) = pick(locale, catalogs.iter().map(|c| c.0)) {
            catalogs.iter().filter(|c| c.0 == l).for_each(|c| all.extend(parse(c.1)));
        }
    }
    all
}

/// The texts of a `.po` file. Plurals and contexts are left to Slint.
pub fn parse(po: &str) -> Vec<(String, String)> {
    fn quoted(s: &str) -> String {
        let mut out = String::new();
        let mut chars = s.trim().trim_start_matches('"').chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => break,
                '\\' => match chars.next() { Some('n') => out.push('\n'), Some('t') => out.push('\t'), Some(c) => out.push(c), None => {} },
                c => out.push(c),
            }
        }
        out
    }
    let mut all: Vec<(String, String)> = Vec::new();
    let mut second = None; // which half a continued line belongs to
    for line in po.lines().map(str::trim) {
        if let Some(t) = line.strip_prefix("msgid ") {
            all.push((quoted(t), String::new()));
            second = Some(false);
        } else if let (Some(t), Some(last)) = (line.strip_prefix("msgstr "), all.last_mut()) {
            last.1 = quoted(t);
            second = Some(true);
        } else if let (true, Some(half), Some(last)) = (line.starts_with('"'), second, all.last_mut()) {
            if half { &mut last.1 } else { &mut last.0 }.push_str(&quoted(line));
        } else {
            second = None;
        }
    }
    all.retain(|(id, text)| !id.is_empty() && !text.is_empty());
    all
}

/// A text in the phone's language, or as it is. For a part that changes:
/// `tr("Hello {}").replace("{}", name)`.
pub fn tr(text: &str) -> String { CHOSEN.read().unwrap().texts.get(text).cloned().unwrap_or_else(|| text.into()) }

/// The phone's locale, such as "pt_PT.UTF-8".
pub fn locale() -> String { CHOSEN.read().unwrap().locale.clone() }

/// Another locale than the phone's, for tests. Windows made afterwards use it.
pub fn set(locale: &str) {
    let mut c = CHOSEN.write().unwrap();
    c.texts = texts(locale, c.app);
    c.locale = locale.into();
}

/// `prepare!` calls this, once the window is made: the app's own translations.
pub fn start(app: &'static [(&'static str, &'static str)]) {
    let mut c = CHOSEN.write().unwrap();
    c.app = app;
    c.texts = texts(&c.locale, app);
    let language = pick(&c.locale, app.iter().map(|a| a.0)).unwrap_or("");
    drop(c);
    if !app.is_empty() {
        if let Err(e) = slint::select_bundled_translation(language) {
            eprintln!("azulejo: {e}");
        }
    }
}
