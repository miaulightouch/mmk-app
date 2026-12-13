//! Test support for the rebuild of the app, module by module (`spec/README.md`): what a module's tests need to feed the old
//! code (the oracle) and the new code the same inputs. Everything here is made by code; no captured data and no game data
//! enters this public repository.
//!
//! - [`events`]: builders of the core's events (`v1::Event`).
//! - [`sessions`]: proptest strategies of event streams that look like a session (a few players and monsters, zone
//!   changes, long idle gaps), for state-aware tests.
//! - [`ext`]: extensions made in their folder and zip forms, and the library of the test backend (`testkit-backend`).
//!
//! This crate is only ever a dev-dependency.

pub mod events;
pub mod ext;
pub mod sessions;

/// The core a test runs against: the file `MMK_CORE_DLL` names (the variable the app reads too), if it is there.
/// Tests that need a core skip when there is none; see `spec/README.md` for where CI gets one.
pub fn core_dll() -> Option<std::path::PathBuf> {
    std::env::var_os("MMK_CORE_DLL")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_file())
}
