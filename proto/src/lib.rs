//! The contract between MMK and its core, generated from `proto/mmk.proto`: see that file for
//! what each message means and how versions work.

/// Messages of the contract (`mmk.v1`).
pub mod v1 {
    include!(concat!(env!("OUT_DIR"), "/mmk.v1.rs"));
}

/// The core's C functions (`mmk_core.dll`).
pub mod abi;

pub use prost::Message;

/// Contract version. A core is loaded only when its major version is this one; what a minor version may change is at
/// the top of `proto/mmk.proto`.
pub const CONTRACT_MAJOR: u32 = 1;
pub const CONTRACT_MINOR: u32 = 21;

/// `Hit.skill` (and `HitCorrected.skill`) of extra damage that belongs to no skill or status effect.
pub const EXTRA_SKILL: u32 = 1;
/// Set in `Hit.skill` when the damage is a status effect's: the other bits are the effect's status effect key.
pub const EFFECT_SKILL: u32 = 1 << 31;

#[cfg(test)]
mod tests {
    /// This crate's version is the contract's (CONTRIBUTING.md): bump them together.
    #[test]
    fn crate_version_is_the_contract_version() {
        assert_eq!(
            env!("CARGO_PKG_VERSION"),
            format!("{}.{}.0", super::CONTRACT_MAJOR, super::CONTRACT_MINOR)
        );
    }
}
