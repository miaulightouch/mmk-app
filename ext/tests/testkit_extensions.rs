//! The harness works from this crate: extensions made by the test support are read by the host (spec/README.md). The
//! first use of the support every module's oracle tests build on.
#![cfg(feature = "host")]

use mmk_ext::host::{Manifest, zip_manifest};
use mmk_testkit::ext;

#[test]
fn made_extensions_are_read_in_both_forms() {
    assert_eq!(
        Manifest::parse(ext::manifest("ok-1").as_bytes())
            .unwrap()
            .id,
        "ok-1"
    );
    let m = zip_manifest(std::io::Cursor::new(ext::zip_bytes("ok-2"))).unwrap();
    assert_eq!(m.id, "ok-2");
}
