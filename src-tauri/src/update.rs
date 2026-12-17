//! Offline signed pair bootstrap. The launcher never overwrites a running image.
use ring::{
    digest::{SHA256, digest},
    signature::{ED25519, UnparsedPublicKey},
};
use std::{
    fs,
    io::{self, Read},
    path::Path,
    process::Command,
};

pub(crate) mod health;

const MAGIC: &[u8; 8] = b"MMKPAIR1";
const PAIR: [&str; 2] = ["mmk.exe", "mmk-core.exe"];
const MANIFEST: &str = "pair.sig";

fn limited(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    if bytes.is_empty() || bytes.len() as u64 > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

fn verify(dir: &Path, key: &[u8], stage: Option<&Path>) -> io::Result<u64> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidData);
    let manifest = limited(&dir.join(MANIFEST), 144)?;
    if manifest.len() != 144 || !manifest.starts_with(MAGIC) {
        return Err(invalid());
    }
    let (msg, sig) = manifest.split_at(80);
    UnparsedPublicKey::new(&ED25519, key)
        .verify(msg, sig)
        .map_err(|_| invalid())?;
    let version = u64::from_le_bytes(msg[8..16].try_into().unwrap());
    if version == 0 {
        return Err(invalid());
    }
    for (filename, expected) in PAIR.into_iter().zip(msg[16..].chunks_exact(32)) {
        let bytes = limited(&dir.join(filename), 128 * 1024 * 1024)?;
        if digest(&SHA256, &bytes).as_ref() != expected {
            return Err(invalid());
        }
        if let Some(dest) = stage {
            fs::write(dest.join(filename), bytes)?;
        }
    }
    if let Some(dest) = stage {
        fs::write(dest.join(MANIFEST), manifest)?;
    }
    Ok(version)
}

fn stage_update(root: &Path, versions: &Path, latest: u64, key: &[u8]) -> io::Result<()> {
    let feed = root.join("update");
    if !feed.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(versions)?;
    let version = verify(&feed, key, None)?;
    if version <= latest {
        return Ok(());
    }
    let tmp = tempfile::tempdir_in(versions)?;
    if verify(&feed, key, Some(tmp.path()))? != version {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let dest = versions.join(version.to_string());
    if dest.exists() {
        if verify(&dest, key, None).ok() == Some(version) {
            return Ok(());
        }
        let broken = tempfile::tempdir_in(versions)?;
        fs::rename(&dest, broken.path().join("old"))?;
        if let Err(e) = fs::rename(tmp.path(), &dest) {
            if fs::rename(broken.path().join("old"), &dest).is_err() {
                let _ = broken.keep();
            }
            return Err(e);
        }
        // Keep unrelated files from the invalid directory for manual inspection.
        let _ = broken.keep();
        return Ok(());
    }
    fs::rename(tmp.path(), dest)
}

fn versions_at(path: &Path) -> Vec<u64> {
    let mut versions = Vec::new();
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                if let Ok(version) = entry.file_name().to_string_lossy().parse::<u64>() {
                    versions.push(version);
                }
            }
        }
    }
    versions.sort_unstable_by(|a, b| b.cmp(a));
    versions
}

fn activate(
    root: &Path,
    key: &[u8],
    recording_only: bool,
    mut launch: impl FnMut(&Path) -> io::Result<bool>,
) -> io::Result<bool> {
    // The signature does not attest support for --recording-only. A fallback
    // ignoring the option would start live capture. Require a direct pair.
    if recording_only {
        return Ok(false);
    }
    let versions = root.join("versions");
    let last = versions_at(&versions)
        .into_iter()
        .find(|v| verify(&versions.join(v.to_string()), key, None).ok() == Some(*v))
        .unwrap_or_default();
    if stage_update(root, &versions, last, key).is_err() {
        eprintln!("MMK update rejected; keeping previous version");
    }
    for version in versions_at(&versions) {
        let dir = versions.join(version.to_string());
        if verify(&dir, key, None).ok() == Some(version) && launch(&dir)? {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn bootstrap(recording_only: bool) -> bool {
    let Some(hex) = option_env!("MMK_RELEASE_PUBKEY") else {
        return false;
    };
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return true;
    }
    let key: Vec<u8> = (0..64)
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect();
    let Ok(exe) = std::env::current_exe() else {
        return true;
    };
    let Some(root) = exe.parent() else {
        return true;
    };
    if root.join(MANIFEST).is_file() {
        return !(exe.file_name() == Some(std::ffi::OsStr::new(PAIR[0]))
            && verify(root, &key, None).is_ok());
    }
    let _ = activate(root, &key, recording_only, |dir| {
        let mut cmd = Command::new(dir.join(PAIR[0]));
        cmd.args(std::env::args_os().skip(1))
            .env_remove("MMK_CORE_PATH");
        health::launch(cmd, std::time::Duration::from_secs(30)).map(|child| child.is_some())
    });
    true
}
#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    #[test]
    fn tampered_package_keeps_previous_and_empty_root_gets_both() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let feed = root.join("update");
        fs::create_dir(&feed).unwrap();
        let key = Ed25519KeyPair::from_pkcs8(
            Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new())
                .unwrap()
                .as_ref(),
        )
        .unwrap();
        let publish = |version: u64| {
            let mut msg = MAGIC.to_vec();
            msg.extend(version.to_le_bytes());
            for filename in PAIR {
                let bytes = format!("{filename}-{version}");
                fs::write(feed.join(filename), &bytes).unwrap();
                msg.extend(digest(&SHA256, bytes.as_bytes()).as_ref());
            }
            let sig = key.sign(&msg);
            msg.extend(sig.as_ref());
            fs::write(feed.join(MANIFEST), msg).unwrap();
        };
        let launch = |fail: bool| {
            let mut started = None;
            activate(root, key.public_key().as_ref(), false, |dir| {
                let version = dir
                    .file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .parse::<u64>()
                    .unwrap();
                if fail && version == 2 {
                    return Ok(false);
                }
                for name in PAIR {
                    assert_eq!(
                        fs::read_to_string(dir.join(name)).unwrap(),
                        format!("{name}-{version}")
                    );
                }
                started = Some(version);
                Ok(true)
            })
            .unwrap();
            started
        };
        fs::create_dir_all(root.join("versions/999")).unwrap();
        assert_eq!(launch(false), None);
        publish(1);
        assert_eq!(launch(false), Some(1));
        // Even a valid signed fallback may predate recording-only support.
        assert!(!activate(root, key.public_key().as_ref(), true, |_| {
            panic!("recording-only must not delegate to an unknown version")
        })
        .unwrap());
        for file in [MANIFEST, PAIR[0], PAIR[1]] {
            publish(2);
            fs::write(feed.join(file), b"altered").unwrap();
            assert_eq!(launch(false), Some(1));
        }
        publish(2);
        assert_eq!(launch(true), Some(1));
        assert_eq!(launch(false), Some(2));

        publish(1);
        assert_eq!(launch(false), Some(2));
        fs::write(root.join("versions/2/mmk.exe"), b"broken").unwrap();
        assert_eq!(launch(false), Some(1));
        publish(2);
        assert_eq!(launch(false), Some(2));
    }
    #[test]
    #[ignore = "local portable pair"]
    fn first_run_real_pair() {
        let pair = std::path::PathBuf::from(std::env::var_os("MMK_PORTABLE_TEST").unwrap());
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let feed = root.join("update");
        fs::create_dir(&feed).unwrap();
        let key = Ed25519KeyPair::from_pkcs8(
            Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new())
                .unwrap()
                .as_ref(),
        )
        .unwrap();
        let mut msg = MAGIC.to_vec();
        msg.extend(1u64.to_le_bytes());
        for filename in PAIR {
            let bytes = fs::read(pair.join(filename)).unwrap();
            msg.extend(digest(&SHA256, &bytes).as_ref());
            fs::write(feed.join(filename), bytes).unwrap();
        }
        let sig = key.sign(&msg);
        msg.extend(sig.as_ref());
        fs::write(feed.join(MANIFEST), msg).unwrap();
        assert!(
            activate(root, key.public_key().as_ref(), false, |dir| {
                assert_eq!(
                    fs::read(dir.join(PAIR[0])).unwrap(),
                    fs::read(pair.join(PAIR[0])).unwrap()
                );
                Ok(Command::new(dir.join(PAIR[1]))
                    .arg("--version")
                    .output()
                    .unwrap()
                    .status
                    .success())
            })
            .unwrap()
        );
    }
}
