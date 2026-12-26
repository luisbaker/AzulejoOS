// SPDX-License-Identifier: MIT
//! Report package metadata without installing or running the app.
use quick_xml::{events::Event, Reader};
use serde_json::{json, Value};
use std::{
    error::Error,
    fs::File,
    io::{Read, Seek},
};
use zip::ZipArchive;

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const LIMIT: u64 = 512 * 1024;

fn inspect(input: impl Read + Seek) -> Result<Value> {
    let mut zip = ZipArchive::new(input)?;
    let mut found = None;
    for (i, path) in zip.file_names().enumerate() {
        let kind = match path.to_ascii_lowercase().as_str() {
            "wmappmanifest.xml" => "xap",
            "appxmanifest.xml" => "appx",
            _ => continue,
        };
        if found.replace((i, kind)).is_some() {
            return Err("ambiguous package manifests".into());
        }
    }
    let (index, kind) = found.ok_or("no supported manifest")?;
    let entry = zip.by_index(index)?;
    if entry.size() > LIMIT {
        return Err("manifest too large".into());
    }
    let mut data = Vec::new();
    entry.take(LIMIT + 1).read_to_end(&mut data)?;
    if data.len() as u64 > LIMIT {
        return Err("manifest too large".into());
    }
    manifest(kind, &data)
}

fn manifest(kind: &str, data: &[u8]) -> Result<Value> {
    let (root, identity, key) = if kind == "xap" {
        ("Deployment", "App", "ProductID")
    } else {
        ("Package", "Identity", "Name")
    };
    let mut reader = Reader::from_reader(data);
    reader.config_mut().expand_empty_elements = true;
    let mut depth = 0;
    let mut seen = false;
    let mut report = json!({"format":kind, "runnable":false, "capabilities":[]});
    loop {
        match reader.read_event()? {
            Event::Start(e) => {
                let tag = e.local_name();
                let tag = std::str::from_utf8(tag.as_ref())?;
                if depth == 0 && (seen || tag != root) {
                    return Err("unexpected document root".into());
                }
                seen = true;
                let attr = |name: &str| -> Result<Option<String>> {
                    Ok(e.try_get_attribute(name)?
                        .map(|a| {
                            a.decode_and_unescape_value(reader.decoder())
                                .map(|v| v.into_owned())
                        })
                        .transpose()?)
                };
                if depth == 1 && tag == identity {
                    if !report["id"].is_null() {
                        return Err("multiple app identities".into());
                    }
                    report["id"] = json!(attr(key)?
                        .filter(|s| !s.trim().is_empty())
                        .ok_or("missing app id")?);
                    report["version"] = json!(attr("Version")?);
                    report["architecture"] = json!(attr("ProcessorArchitecture")?);
                }
                if matches!(tag, "Capability" | "DeviceCapability") {
                    if let Some(name) = attr("Name")? {
                        report["capabilities"]
                            .as_array_mut()
                            .unwrap()
                            .push(json!(name));
                    }
                }
                depth += 1;
            }
            Event::End(_) => depth -= 1,
            Event::DocType(_) => return Err("unsupported document type".into()),
            Event::Eof => break,
            _ => {}
        }
    }
    if depth != 0 || report["id"].is_null() {
        return Err("incomplete app manifest".into());
    }
    Ok(report)
}

fn main() -> Result<()> {
    let path = std::env::args_os()
        .nth(1)
        .ok_or("usage: azulejo-legacy PACKAGE")?;
    println!("{}", inspect(File::open(path)?)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::{write::SimpleFileOptions, ZipWriter};

    fn package(files: &[(&str, &str)]) -> Result<Value> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, body) in files {
            zip.start_file(*name, SimpleFileOptions::default())?;
            zip.write_all(body.as_bytes())?;
        }
        let mut input = zip.finish()?;
        input.set_position(0);
        inspect(input)
    }

    #[test]
    fn reads_xap() {
        let report = package(&[("WMAppManifest.xml", r#"<Deployment><App ProductID="demo" Version="1.0"><Capabilities><Capability Name="ID_CAP_NETWORKING"/></Capabilities></App></Deployment>"#)]).unwrap();
        assert_eq!(report["id"], "demo");
        assert_eq!(report["format"], "xap");
        assert_eq!(report["capabilities"], json!(["ID_CAP_NETWORKING"]));
        assert_eq!(report["runnable"], false);
    }

    #[test]
    fn reads_appx() {
        let report = package(&[("AppxManifest.xml", r#"<Package xmlns:m="urn:test"><Identity Name="sample" ProcessorArchitecture="arm"/><Capabilities><m:DeviceCapability Name="microphone"/></Capabilities></Package>"#)]).unwrap();
        assert_eq!(report["architecture"], "arm");
        assert_eq!(report["format"], "appx");
        assert_eq!(report["capabilities"], json!(["microphone"]));
    }

    #[test]
    fn rejects_missing_ambiguous_and_oversized_manifests() {
        assert!(package(&[("../WMAppManifest.xml", "")]).is_err());
        assert!(package(&[("WMAppManifest.xml", ""), ("AppxManifest.xml", "")]).is_err());
        assert!(package(&[("AppxManifest.xml", &"x".repeat(LIMIT as usize + 1))]).is_err());
    }

    #[test]
    fn rejects_incomplete_and_duplicate_identities() {
        for xml in [
            "<Package/>",
            "<Package><Identity Name='a'/>",
            "<Package><Identity Name='a'/><Identity Name='b'/></Package>",
        ] {
            assert!(manifest("appx", xml.as_bytes()).is_err());
        }
    }
}
