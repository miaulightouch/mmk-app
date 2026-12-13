//! Extensions as the host finds them: a folder holding `manifest.json`, or a `.zip` holding the same.

use std::io::Write;
use std::path::Path;

/// The texts of a manifest, in the app's languages.
pub const LOCALES: &str = r#"{"zh-TW":{"n":"Name zh","t":"Page zh"},"ja":{"n":"Name ja","t":"Page ja"},"en":{"n":"Name","t":"Page"}}"#;

/// A manifest without a backend, for the contract major version this build speaks.
pub fn manifest(id: &str) -> String {
    format!(
        r#"{{"id":"{id}","name":"n","version":"1.0.0","contract":{},"ui":{{"entry":"ui/index.js","pages":[{{"id":"main","title":"t"}}]}},"locales":{LOCALES}}}"#,
        mmk_proto::CONTRACT_MAJOR
    )
}

/// The files of an extension: its manifest and its page entry.
pub fn files(id: &str) -> Vec<(String, Vec<u8>)> {
    vec![
        ("manifest.json".into(), manifest(id).into_bytes()),
        ("ui/index.js".into(), b"export default {}".to_vec()),
    ]
}

/// The extension as a folder `dir/<id>`.
pub fn write_folder(dir: &Path, id: &str) -> std::io::Result<()> {
    for (name, bytes) in files(id) {
        let path = dir.join(id).join(&name);
        std::fs::create_dir_all(path.parent().expect("a file has a folder"))?;
        std::fs::write(path, bytes)?;
    }
    Ok(())
}

/// The extension as a zip, the way a release carries it.
pub fn zip_bytes(id: &str) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    for (name, bytes) in files(id) {
        zip.start_file(name, opts).expect("start a zip entry");
        zip.write_all(&bytes).expect("write a zip entry");
    }
    zip.finish().expect("finish the zip").into_inner()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_zip_holds_the_manifest() {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(super::zip_bytes("ok-1"))).unwrap();
        let names: Vec<String> = (0..z.len())
            .map(|i| z.by_index(i).unwrap().name().to_string())
            .collect();
        assert_eq!(names, ["manifest.json", "ui/index.js"]);
    }
}
