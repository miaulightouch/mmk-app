//! Extensions as the host finds them: a folder holding `manifest.json`, or a `.zip` holding the same.

use std::io::Write;
use std::path::{Path, PathBuf};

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

/// The file name of a library made from the crate `testkit_backend` (what `cargo build` writes).
fn backend_file_name() -> &'static str {
    if cfg!(windows) {
        "testkit_backend.dll"
    } else if cfg!(target_os = "macos") {
        "libtestkit_backend.dylib"
    } else {
        "libtestkit_backend.so"
    }
}

/// Where cargo puts this run's build output: `CARGO_TARGET_DIR`, else the folder above the test program's `<profile>/deps`.
fn target_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("CARGO_TARGET_DIR") {
        return PathBuf::from(d);
    }
    let exe = std::env::current_exe().expect("the test program's path");
    match exe.ancestors().nth(3) {
        Some(t) if exe.parent().is_some_and(|d| d.ends_with("deps")) => t.to_path_buf(),
        _ => Path::new(env!("CARGO_MANIFEST_DIR")).join("../target"),
    }
}

/// The backend library of the crate `testkit-backend` (it speaks the extension C ABI and does what a script in the
/// extension's data folder tells it; see that crate), built with these cargo `features`, as a file to copy into an
/// extension's folder under the name the host looks for (`libloading::library_filename(<manifest backend>)`).
///
/// It is built when first asked for, once per process and variant, by a nested `cargo build` (the `CARGO` the test
/// runs under, the dev profile without debug information: a smaller file to copy) into `<target>/testkit-backend`, which keeps the dependencies between variants.
/// `MMK_TEST_BACKEND_DIR` names a folder of prebuilt ones instead: `<dir>/<features joined by +, or "default">/<file>`.
pub fn backend(features: &[&str]) -> PathBuf {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static BUILT: OnceLock<Mutex<HashMap<String, PathBuf>>> = OnceLock::new();
    let key = if features.is_empty() {
        "default".to_string()
    } else {
        features.join("+")
    };
    if let Some(dir) = std::env::var_os("MMK_TEST_BACKEND_DIR") {
        let p = PathBuf::from(dir).join(&key).join(backend_file_name());
        assert!(p.is_file(), "MMK_TEST_BACKEND_DIR has no {}", p.display());
        return p;
    }
    let mut built = BUILT
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(p) = built.get(&key) {
        return p.clone();
    }
    let root = target_dir().join("testkit-backend");
    std::fs::create_dir_all(&root).expect("create the backend folder");
    // One build at a time across test programs: cargo writes the same file for every variant.
    let lock = std::fs::File::create(root.join("build.lock")).expect("create the lock file");
    lock.lock().expect("lock the backend folder");
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut cmd = std::process::Command::new(cargo);
    cmd.args([
        "build",
        "-p",
        "testkit-backend",
        "--message-format=json-render-diagnostics",
    ])
    .args(["--config", "profile.dev.debug=0"])
    .arg("--target-dir")
    .arg(&root)
    .current_dir(env!("CARGO_MANIFEST_DIR"));
    if !features.is_empty() {
        cmd.arg("--features").arg(features.join(","));
    }
    let out = cmd.output().expect("run cargo");
    assert!(
        out.status.success(),
        "building the test backend {key}:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let made = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|m| m["reason"] == "compiler-artifact" && m["target"]["name"] == "testkit_backend")
        .filter_map(|m| m["filenames"][0].as_str().map(PathBuf::from))
        .last()
        .expect("cargo built the backend library");
    // Kept apart from the next variant's build, which writes the same file.
    let to = root.join("variants").join(&key).join(backend_file_name());
    std::fs::create_dir_all(to.parent().expect("a folder")).expect("create the variant folder");
    let new = std::fs::read(&made).expect("read the built library");
    if std::fs::read(&to).ok().as_deref() != Some(&new) {
        std::fs::write(&to, new).expect("keep the built library");
    }
    lock.unlock().expect("unlock the backend folder");
    built.insert(key, to.clone());
    to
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
