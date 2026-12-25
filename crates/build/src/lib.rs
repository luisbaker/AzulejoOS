// SPDX-License-Identifier: MIT
//! For an app's `build.rs`: `azulejo_build::compile("ui/main.slint")`.
//! The components are then imported from `"@azulejo"`, and the translations
//! in `lang/*.po` go into the program.

use std::{collections::{BTreeMap, HashMap}, env, fmt::Write, fs, io, path::{Path, PathBuf}};

pub fn compile(main: &str) {
    if let Err(e) = try_compile(main) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn try_compile(main: &str) -> Result<(), Box<dyn std::error::Error>> {
    let sdk = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../azulejo"));
    // Tests find elements by name, which needs their names kept.
    let debug = env::var("PROFILE").as_deref() != Ok("release");
    let mut config = slint_build::CompilerConfiguration::new()
        .with_library_paths(HashMap::from([("azulejo".to_string(), sdk.join("ui/azulejo.slint"))]))
        .with_default_translation_context(slint_build::DefaultTranslationContext::None)
        .with_debug_info(debug);
    let out = PathBuf::from(env::var("OUT_DIR")?);
    let app = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?);
    let languages = languages(&app.join("lang"), &sdk.join("lang"))?;
    if !languages.is_empty() {
        let folder = out.join("lang");
        write_catalogs(&folder, &env::var("CARGO_PKG_NAME")?, &languages)?;
        config = config.with_bundled_translations(folder);
    }
    // The same texts again, for `azulejo::tr`.
    let mut table = String::from("&[");
    for (language, po) in &languages { write!(table, "({language:?}, {po:?}), ")?; }
    fs::write(out.join("azulejo-lang.rs"), table + "]")?;
    Ok(slint_build::compile_with_config(main, config)?)
}

/// The app's catalog for each of its languages, then the SDK's for the same one.
fn languages(app: &Path, sdk: &Path) -> io::Result<BTreeMap<String, String>> {
    for dir in [app, sdk] {
        println!("cargo:rerun-if-changed={}", dir.display());
    }
    let mut found = BTreeMap::new();
    for file in fs::read_dir(app).into_iter().flatten().flatten().map(|f| f.path()) {
        let (Some("po"), Some(language)) = (file.extension().and_then(|e| e.to_str()), file.file_stem().and_then(|s| s.to_str())) else { continue };
        let mut po = fs::read_to_string(&file)?.replace("\r\n", "\n");
        if let Ok(more) = fs::read_to_string(sdk.join(format!("{language}.po"))) {
            // Without its header, which ends at the first empty line.
            let more = more.replace("\r\n", "\n");
            po = format!("{}\n\n{}", po.trim_end(), more.split_once("\n\n").map_or("", |(_, texts)| texts));
        }
        found.insert(language.to_string(), po);
    }
    Ok(found)
}

/// Where the Slint compiler looks for them.
fn write_catalogs(folder: &Path, domain: &str, languages: &BTreeMap<String, String>) -> io::Result<()> {
    if folder.exists() { fs::remove_dir_all(folder)?; }
    for (language, po) in languages {
        let dir = folder.join(language).join("LC_MESSAGES");
        fs::create_dir_all(&dir)?;
        fs::write(dir.join(format!("{domain}.po")), po)?;
    }
    Ok(())
}
