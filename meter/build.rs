//! [`record::RULES_VERSION`](src/record.rs): the fingerprint of the code that turns a record into numbers, so
//! summaries worked out by other code are worked out again, with nobody having to remember to bump a number.

include!("fingerprint.rs");

fn main() {
    for d in ["src", "../proto/src", "../proto/proto"] {
        println!("cargo:rerun-if-changed={d}");
    }
    let dir =
        std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let v = fingerprint_of(&rules_files(&dir));
    std::fs::write(out.join("rules_version.rs"), format!("{v:#018x}"))
        .unwrap_or_else(|e| panic!("{}: {e}", out.display()));
}
