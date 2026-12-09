//! HTTPS for the web view through Tailscale. A phone keeps its screen on only for a secure page; a page from
//! this PC over http on the home network is not one. When this PC is on a tailnet with HTTPS turned on, its
//! name there (`<machine>.<tailnet>.ts.net`) has a certificate from a public authority, which `tailscale cert`
//! fetches (and renews when it nears its end); devices on the tailnet then open the page over https with
//! nothing to install. Without Tailscale, or with HTTPS off, the page is served over http only.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio_rustls::rustls;

/// The tailnet name and certificate, or why there is none.
#[derive(Clone)]
pub enum Https {
    /// `<machine>.<tailnet>.ts.net`, and the TLS settings with its certificate.
    Ready {
        domain: String,
        config: Arc<rustls::ServerConfig>,
    },
    /// Why not, to show.
    Off(String),
}

/// Tailscale's command line, where its installer puts it, or on the path.
fn exe() -> Option<PathBuf> {
    let installed = std::env::var_os("ProgramFiles")
        .map(|p| PathBuf::from(p).join("Tailscale").join("tailscale.exe"));
    installed.filter(|p| p.is_file()).or_else(|| {
        std::env::var_os("PATH").and_then(|path| {
            std::env::split_paths(&path)
                .map(|d| d.join("tailscale.exe"))
                .find(|p| p.is_file())
        })
    })
}

/// Tailscale is installed on this PC.
pub fn installed() -> bool {
    exe().is_some()
}

fn run(exe: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = std::process::Command::new(exe);
    cmd.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window.
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// This PC's name on its tailnet, from `tailscale status --json`; or why there is none.
fn domain(exe: &Path) -> Result<String, String> {
    let status = run(exe, &["status", "--json"])
        .map_err(|e| crate::msg::with("err.tailscale.noResponse", &[("e", &e)]))?;
    let v: serde_json::Value = serde_json::from_str(&status).map_err(|e| e.to_string())?;
    if v["BackendState"].as_str() != Some("Running") {
        return Err("err.tailscale.notConnected".into());
    }
    let name = v["Self"]["DNSName"]
        .as_str()
        .unwrap_or("")
        .trim_end_matches('.')
        .to_string();
    let domains: Vec<&str> = v["CertDomains"]
        .as_array()
        .map(|a| a.iter().filter_map(|d| d.as_str()).collect())
        .unwrap_or_default();
    if name.is_empty() || !domains.contains(&name.as_str()) {
        return Err("err.tailscale.httpsOff".into());
    }
    Ok(name)
}

/// Fetch (or renew) this PC's certificate into `dir` and read it; `tailscale cert` keeps it and renews it
/// only when it nears its end, so this is cheap to repeat.
fn certificate(exe: &Path, dir: &Path, domain: &str) -> Result<Arc<rustls::ServerConfig>, String> {
    use rustls_pki_types::pem::PemObject;
    use rustls_pki_types::{CertificateDer, PrivateKeyDer};
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let (cert, key) = (dir.join("cert.pem"), dir.join("key.pem"));
    let (c, k) = (
        cert.to_string_lossy().into_owned(),
        key.to_string_lossy().into_owned(),
    );
    run(exe, &["cert", "--cert-file", &c, "--key-file", &k, domain])
        .map_err(|e| crate::msg::with("err.tailscale.certFailed", &[("e", &e)]))?;
    let chain = CertificateDer::pem_file_iter(&cert)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    let key = PrivateKeyDer::from_pem_file(&key).map_err(|e| e.to_string())?;
    // ring rather than aws-lc-rs (which needs CMake and NASM to build); without post-quantum key exchange.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .map_err(|e| e.to_string())?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(config))
}

/// This PC's name on its tailnet right now (a quick local call), or why there is none. The name changes when
/// the PC moves to another tailnet.
pub fn current_domain() -> Result<String, String> {
    let exe = exe().ok_or_else(|| "err.tailscale.notInstalled".to_string())?;
    domain(&exe)
}

/// HTTPS for `domain` (from [`current_domain`]), with its certificate kept in `dir` (a folder of its own in the
/// data folder). Blocks (the first certificate can take half a minute).
pub fn https_for(dir: &Path, domain: &str) -> Https {
    let Some(exe) = exe() else {
        return Https::Off("err.tailscale.notInstalled".into());
    };
    match certificate(&exe, dir, domain) {
        Ok(config) => Https::Ready {
            domain: domain.to_string(),
            config,
        },
        Err(why) => Https::Off(why),
    }
}

/// A Tailscale address (100.64.0.0/10, or fd7a:115c:a1e0::/48).
pub fn is_tailnet_ip(ip: &std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v) => v.octets()[0] == 100 && (v.octets()[1] & 0xc0) == 64,
        std::net::IpAddr::V6(v) => v.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_tailnet_addresses() {
        assert!(is_tailnet_ip(&"100.64.0.1".parse().unwrap()));
        assert!(is_tailnet_ip(&"100.127.255.254".parse().unwrap()));
        assert!(!is_tailnet_ip(&"100.63.255.255".parse().unwrap()));
        assert!(!is_tailnet_ip(&"100.128.0.1".parse().unwrap()));
        assert!(!is_tailnet_ip(&"192.168.1.2".parse().unwrap()));
        assert!(is_tailnet_ip(&"fd7a:115c:a1e0::1".parse().unwrap()));
    }
}
