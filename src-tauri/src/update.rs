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

#[derive(Debug, PartialEq)]
enum Failure {
    Launcher,
    Package,
    DirectPair,
    RecordingOnly,
    Startup,
    Interrupted,
}

impl Failure {
    fn message(self) -> &'static str {
        use crate::meter::field_recording::Locale::*;
        match (self, crate::desktop::native_locale(None)) {
            (Self::Launcher, TraditionalChinese) => {
                "無法驗證更新。請從可信來源重新取得完整的 MMK 啟動器。"
            }
            (Self::Launcher, Japanese) => {
                "更新を検証できません。信頼できる配布元から MMK ランチャーを再取得してください。"
            }
            (Self::Launcher, English) => {
                "Cannot verify updates. Get a fresh MMK launcher from a trusted source."
            }
            (Self::DirectPair, TraditionalChinese) => {
                "無法驗證此配對包。請從可信來源取得完整的簽章包，將 mmk.exe、mmk-core.exe 和 pair.sig 一起解壓縮到新的空資料夾，直接執行其中的 mmk.exe。"
            }
            (Self::DirectPair, Japanese) => {
                "このパッケージを検証できません。信頼できる署名済みパッケージの mmk.exe、mmk-core.exe、pair.sig を新しい空のフォルダーに展開し、そこから mmk.exe を直接実行してください。"
            }
            (Self::DirectPair, English) => {
                "Cannot verify this package. Extract mmk.exe, mmk-core.exe and pair.sig from one trusted signed package into a new empty folder. Run mmk.exe directly from that folder."
            }
            (Self::Package, TraditionalChinese) => {
                "找不到可驗證的 MMK 版本。請從可信來源取得完整的簽章包，將 mmk.exe、mmk-core.exe 和 pair.sig 一起解壓縮到啟動器旁的 update 資料夾，確認資料夾可寫入，再重開啟動器。"
            }
            (Self::Package, Japanese) => {
                "検証可能な MMK がありません。信頼できる署名済みパッケージの mmk.exe、mmk-core.exe、pair.sig をランチャーの隣の update フォルダーに展開し、書き込み権限を確認してランチャーを再起動してください。"
            }
            (Self::Package, English) => {
                "No verified MMK version is available. Extract mmk.exe, mmk-core.exe and pair.sig from one trusted signed package into the update folder beside the launcher. Check write access and restart the launcher."
            }
            (Self::RecordingOnly, TraditionalChinese) => {
                "啟動器無法轉交隔離錄檔模式。請用支援此模式的完整配對包直接執行 mmk.exe --recording-only。"
            }
            (Self::RecordingOnly, Japanese) => {
                "ランチャーから録画専用モードを起動できません。対応する完全なパッケージで mmk.exe --recording-only を直接実行してください。"
            }
            (Self::RecordingOnly, English) => {
                "The launcher cannot forward recording-only mode. Run mmk.exe --recording-only directly in a complete package that supports this mode."
            }
            (Self::Startup, TraditionalChinese) => {
                "已驗證的 MMK 版本都無法啟動。請確認已安裝 WebView2，或將新版完整簽章包解壓縮至 update 資料夾，再重開啟動器。"
            }
            (Self::Startup, Japanese) => {
                "検証済みの MMK を起動できません。WebView2 のインストールを確認するか、新しい署名済みパッケージを update に展開してランチャーを再起動してください。"
            }
            (Self::Startup, English) => {
                "No verified MMK version could start. Check that WebView2 is installed or extract a newer signed package into update, then restart the launcher."
            }
            (Self::Interrupted, TraditionalChinese) => {
                "無法確認 MMK 啟動狀態。請先確認本次啟動的 MMK 已關閉，再重試。"
            }
            (Self::Interrupted, Japanese) => {
                "MMK の起動状態を確認できません。今回起動した MMK が終了したことを確認して再試行してください。"
            }
            (Self::Interrupted, English) => {
                "Cannot confirm startup. Check that this MMK instance has closed before trying again."
            }
        }
    }
}

fn signed_start(
    root: &Path,
    key: &[u8],
    recording_only: bool,
    mut launch: impl FnMut(&Path) -> io::Result<bool>,
) -> Result<(), Failure> {
    let mut attempted = false;
    match activate(root, key, recording_only, |dir| {
        attempted = true;
        launch(dir)
    }) {
        Ok(true) => Ok(()),
        Ok(false) if recording_only => Err(Failure::RecordingOnly),
        Ok(false) if attempted => Err(Failure::Startup),
        Ok(false) => Err(Failure::Package),
        Err(_) => Err(Failure::Interrupted),
    }
}

fn bootstrap_signed(hex: &str, recording_only: bool) -> Result<bool, Failure> {
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Failure::Launcher);
    }
    let key: Vec<u8> = (0..64)
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect();
    let exe = std::env::current_exe().map_err(|_| Failure::Launcher)?;
    bootstrap_at(
        &exe,
        &key,
        recording_only,
        health::Startup::from_launcher().is_some(),
    )
}

fn bootstrap_at(
    exe: &Path,
    key: &[u8],
    recording_only: bool,
    child: bool,
) -> Result<bool, Failure> {
    let root = exe.parent().ok_or(Failure::Launcher)?;
    if root.join(MANIFEST).is_file() || child {
        if exe.file_name() != Some(std::ffi::OsStr::new(PAIR[0]))
            || verify(root, key, None).is_err()
        {
            return Err(Failure::DirectPair);
        }
        return Ok(false);
    }
    signed_start(root, key, recording_only, |dir| {
        let mut cmd = Command::new(dir.join(PAIR[0]));
        cmd.args(std::env::args_os().skip(1))
            .env_remove("MMK_CORE_PATH");
        health::launch(cmd, std::time::Duration::from_secs(30)).map(|child| child.is_some())
    })?;
    Ok(true)
}

pub fn bootstrap(recording_only: bool) -> bool {
    let Some(hex) = option_env!("MMK_RELEASE_PUBKEY") else {
        return false;
    };
    match bootstrap_signed(hex, recording_only) {
        Ok(delegated) => delegated,
        Err(error) => {
            // The launcher owns the dialog. A modal child would block rollback.
            if health::Startup::from_launcher().is_none() {
                use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
                use windows::core::{HSTRING, w};
                let message = HSTRING::from(error.message());
                // SAFETY: the message and title remain valid throughout the modal call.
                unsafe {
                    let _ = MessageBoxW(None, &message, w!("MMK"), MB_OK | MB_ICONERROR);
                }
            }
            std::process::exit(1)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    #[test]
    fn recovery_matches_the_failed_layout() {
        let tmp = tempfile::tempdir().unwrap();
        let exe = tmp.path().join(PAIR[0]);
        let key = [0; 32];
        assert_eq!(
            bootstrap_at(&exe, &key, false, false),
            Err(Failure::Package)
        );
        assert!(Failure::Package.message().contains("update"));
        // Even if the manifest disappeared after launch, do not delegate again.
        assert_eq!(
            bootstrap_at(&exe, &key, false, true),
            Err(Failure::DirectPair)
        );
        fs::write(tmp.path().join(MANIFEST), b"invalid").unwrap();
        assert_eq!(
            bootstrap_at(&exe, &key, false, false),
            Err(Failure::DirectPair)
        );
        let message = Failure::DirectPair.message();
        assert!(!message.contains("update"));
        for name in [PAIR[0], PAIR[1], MANIFEST] {
            assert!(message.contains(name));
        }
    }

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
        let start = |result: io::Result<bool>| {
            let mut result = Some(result);
            signed_start(root, key.public_key().as_ref(), false, |_| {
                result.take().unwrap()
            })
        };
        assert_eq!(start(Ok(true)), Err(Failure::Package));
        publish(1);
        assert_eq!(
            bootstrap_at(&feed.join(PAIR[0]), key.public_key().as_ref(), true, false),
            Ok(false)
        );
        assert_eq!(start(Ok(false)), Err(Failure::Startup));
        assert_eq!(
            start(Err(io::ErrorKind::Other.into())),
            Err(Failure::Interrupted)
        );
        assert_eq!(start(Ok(true)), Ok(()));
        assert_eq!(launch(false), Some(1));
        // Even a valid signed fallback may predate recording-only support.
        assert_eq!(
            signed_start(root, key.public_key().as_ref(), true, |_| {
                panic!("recording-only must not delegate to an unknown version")
            }),
            Err(Failure::RecordingOnly)
        );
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
