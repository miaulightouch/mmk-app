//! Web Push to phones (`Channel::Push`): a page opened from another device subscribes through its browser's push
//! service, and the host sends each notice to the subscriptions as an encrypted message (RFC 8291, `aes128gcm`), signed
//! with the host's own key (VAPID, RFC 8292), so the phone shows it with the page closed (`public/sw.js`).
//!
//! The key and the subscriptions belong to the host and the device, not to a game account, so they are kept in one
//! file in the data folder (`push.json`), never in a profile and never in the log (an endpoint is a secret: whoever has
//! it can send to that phone).

use crate::msg::Msg;
use crate::notify::{Channel, Device, Notice, Sink, Undelivered};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use parking_lot::Mutex;
use ring::signature as ecdsa;
use ring::{aead, agreement, hkdf, rand::SecureRandom, rand::SystemRandom};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;
use tauri::{AppHandle, Manager};

/// Subscriptions kept (the least recently added go first): one per device, as the devices are.
const SUBS_MAX: usize = 50;
/// How long the push service keeps a message for a phone that is off (seconds): a late notice is no use.
const TTL: u32 = 3600;
/// A VAPID token is valid this long (at most a day).
const TOKEN_SECS: u64 = 12 * 3600;
/// The size of one encrypted record (RFC 8188), with room for the header: a message is kept below it.
const RECORD: u32 = 4096;
const MESSAGE_MAX: usize = 3000;

/// A browser's subscription (`PushSubscription.toJSON()`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Subscription {
    pub endpoint: String,
    pub keys: SubKeys,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct SubKeys {
    /// The browser's public key (P-256, uncompressed, base64url).
    pub p256dh: String,
    /// Its authentication secret (16 bytes, base64url).
    pub auth: String,
}

/// The push services of the browsers: the host sends only to these (a viewer says where, so not just anywhere).
const SERVICES: [&str; 5] = [
    ".push.apple.com",
    "fcm.googleapis.com",
    ".push.services.mozilla.com",
    ".notify.windows.com",
    "android.googleapis.com",
];

impl Subscription {
    /// Whether it is one this host sends to: https to a browser's push service, with a well-formed key and secret.
    pub fn valid(&self) -> bool {
        let Some(rest) = self.endpoint.strip_prefix("https://") else {
            return false;
        };
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        host_ok(host) && self.parts().is_some() && self.endpoint.len() <= 1024
    }

    fn parts(&self) -> Option<(Vec<u8>, Vec<u8>)> {
        let key = B64.decode(self.keys.p256dh.trim_end_matches('=')).ok()?;
        let auth = B64.decode(self.keys.auth.trim_end_matches('=')).ok()?;
        (key.len() == 65 && key[0] == 4 && auth.len() == 16).then_some((key, auth))
    }

    /// Where it is sent, for the log: the service, never the endpoint itself.
    fn service(&self) -> &str {
        self.endpoint
            .strip_prefix("https://")
            .or_else(|| self.endpoint.strip_prefix("http://"))
            .and_then(|r| r.split(['/', '?']).next())
            .unwrap_or("?")
    }
}

fn host_ok(host: &str) -> bool {
    !host.contains(['@', ':'])
        && SERVICES.iter().any(|s| {
            if s.starts_with('.') {
                host.ends_with(s) && host.len() > s.len()
            } else {
                host == *s
            }
        })
}

#[derive(Default, Serialize, Deserialize)]
struct File {
    /// The host's signing key (PKCS#8, base64url).
    vapid: String,
    /// Subscriptions by the id of the device, and when each was added.
    subs: HashMap<String, (Subscription, f64)>,
}

/// What a phone can ask about itself.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct PushStatus {
    /// The asking device is subscribed.
    pub subscribed: bool,
    /// How many devices are subscribed.
    pub devices: u32,
}

/// The host's key and the subscriptions, kept in `path`.
pub struct Push {
    /// Writes `push.json` with no lock held while the disk is written.
    out: crate::fs::Writer,
    pair: ecdsa::EcdsaKeyPair,
    /// The public key (uncompressed): what a browser subscribes against (`applicationServerKey`).
    public: Vec<u8>,
    file: Mutex<File>,
    /// `path` was there but could not be opened: it is not written over this run (its key and subscriptions would be
    /// lost). Pushes go with a key of this run only.
    unreadable: bool,
}

fn new_pkcs8(rng: &SystemRandom) -> Vec<u8> {
    ecdsa::EcdsaKeyPair::generate_pkcs8(&ecdsa::ECDSA_P256_SHA256_FIXED_SIGNING, rng)
        .map(|d| d.as_ref().to_vec())
        .unwrap_or_default()
}

fn pair_of(pkcs8: &[u8], rng: &SystemRandom) -> Option<ecdsa::EcdsaKeyPair> {
    ecdsa::EcdsaKeyPair::from_pkcs8(&ecdsa::ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8, rng).ok()
}

impl Push {
    /// Read `path` ([`crate::fs::load_json`]: one that does not read is set aside, one that cannot be opened is left as
    /// it is and not written over); with no usable key there, make one (the subscriptions made against another key are
    /// of no use).
    pub fn load(path: PathBuf, found: &crate::fs::Found) -> Self {
        let rng = SystemRandom::new();
        let kept = crate::fs::load_json::<File>("push", &path, found);
        let unreadable = !kept.writable();
        let mut file = kept.or_default();
        let mut made = false;
        let pair = B64
            .decode(&file.vapid)
            .ok()
            .and_then(|p| pair_of(&p, &rng))
            .unwrap_or_else(|| {
                let pkcs8 = new_pkcs8(&rng);
                file.vapid = B64.encode(&pkcs8);
                file.subs.clear();
                made = true;
                pair_of(&pkcs8, &rng).expect("a key just made is usable")
            });
        let public = ecdsa::KeyPair::public_key(&pair).as_ref().to_vec();
        let push = Self {
            out: crate::fs::Writer::new(path),
            pair,
            public,
            file: Mutex::new(file),
            unreadable,
        };
        if made {
            let taken = push.take(&push.file.lock());
            push.save(taken);
        }
        push
    }

    /// What to write of `f`, taken while its lock is held (the content and its place in the order of writes); None
    /// when the file is not to be written over (logged).
    fn take(&self, f: &File) -> Option<(u64, Vec<u8>)> {
        if self.unreadable {
            crate::log::warn(format_args!(
                "push: {} could not be opened at start; not written over",
                self.out.path().display()
            ));
            return None;
        }
        match serde_json::to_vec(f) {
            Ok(b) => Some((self.out.ticket(), b)),
            Err(e) => {
                crate::log::warn(format_args!("push: not kept: {e}"));
                None
            }
        }
    }

    /// Write what [`Push::take`] took, after the lock is let go; a failure is logged.
    fn save(&self, taken: Option<(u64, Vec<u8>)>) {
        let Some((n, b)) = taken else { return };
        if let Err(e) = self.out.write(n, b) {
            crate::log::warn(format_args!("push: {}: {e}", self.out.path().display()));
        }
    }

    /// The public key a browser subscribes against (base64url).
    pub fn key(&self) -> String {
        B64.encode(&self.public)
    }

    /// `id` is subscribed with `sub`; false if that is not one this host sends to.
    pub fn subscribe(&self, id: &str, sub: Subscription, now: f64) -> bool {
        if !sub.valid() || id.is_empty() || id.len() > 64 {
            return false;
        }
        let mut f = self.file.lock();
        f.subs.insert(id.to_string(), (sub, now));
        while f.subs.len() > SUBS_MAX {
            let Some(old) = f
                .subs
                .iter()
                .min_by(|a, b| a.1.1.total_cmp(&b.1.1))
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            f.subs.remove(&old);
        }
        let taken = self.take(&f);
        drop(f);
        self.save(taken);
        true
    }

    pub fn unsubscribe(&self, id: &str) {
        let mut f = self.file.lock();
        if f.subs.remove(id).is_some() {
            let taken = self.take(&f);
            drop(f);
            self.save(taken);
        }
    }

    pub fn status(&self, id: &str) -> PushStatus {
        let f = self.file.lock();
        PushStatus {
            subscribed: f.subs.contains_key(id),
            devices: f.subs.len() as u32,
        }
    }

    fn subs(&self) -> Vec<(String, Subscription)> {
        self.file
            .lock()
            .subs
            .iter()
            .map(|(k, v)| (k.clone(), v.0.clone()))
            .collect()
    }

    /// `Authorization` for a message to `endpoint`'s service (RFC 8292): a token for its origin, signed by the key.
    fn authorization(&self, aud: &str, now: u64) -> Option<String> {
        let jwt = vapid_jwt(&self.pair, aud, now)?;
        Some(format!("vapid t={jwt}, k={}", self.key()))
    }
}

/// Who the token says it is from (a service may want to reach the sender): this project.
fn subject() -> String {
    format!(
        "https://github.com/{}",
        option_env!("MMK_REPO")
            .filter(|r| !r.is_empty())
            .unwrap_or("miaulightouch/mmk-app")
    )
}

/// A JWT (ES256) for `aud`, an origin, valid for `TOKEN_SECS` from `now` (Unix seconds).
fn vapid_jwt(pair: &ecdsa::EcdsaKeyPair, aud: &str, now: u64) -> Option<String> {
    let head = B64.encode(br#"{"typ":"JWT","alg":"ES256"}"#);
    let claims = B64.encode(
        serde_json::json!({ "aud": aud, "exp": now + TOKEN_SECS, "sub": subject() }).to_string(),
    );
    let signed = format!("{head}.{claims}");
    let sig = pair.sign(&SystemRandom::new(), signed.as_bytes()).ok()?;
    Some(format!("{signed}.{}", B64.encode(sig.as_ref())))
}

struct Len(usize);
impl hkdf::KeyType for Len {
    fn len(&self) -> usize {
        self.0
    }
}

fn expand(prk: &hkdf::Prk, info: &[&[u8]], out: &mut [u8]) -> Option<()> {
    prk.expand(info, Len(out.len())).ok()?.fill(out).ok()
}

/// The message `plain` for a browser (its key `ua_public`, its secret `auth`) from a key of ours (`as_public`), when
/// `ecdh` is what the two keys agree on and `salt` is fresh (RFC 8291 §3.3–3.4, then RFC 8188): salt, record size, the
/// key's id (our key) and the one encrypted record.
fn seal(
    ecdh: &[u8],
    ua_public: &[u8],
    as_public: &[u8],
    auth: &[u8],
    salt: &[u8; 16],
    plain: &[u8],
) -> Option<Vec<u8>> {
    let key_info: [&[u8]; 3] = [b"WebPush: info\0", ua_public, as_public];
    let mut ikm = [0u8; 32];
    expand(
        &hkdf::Salt::new(hkdf::HKDF_SHA256, auth).extract(ecdh),
        &key_info,
        &mut ikm,
    )?;
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, salt).extract(&ikm);
    let (mut cek, mut nonce) = ([0u8; 16], [0u8; 12]);
    expand(&prk, &[b"Content-Encoding: aes128gcm\0"], &mut cek)?;
    expand(&prk, &[b"Content-Encoding: nonce\0"], &mut nonce)?;
    // One record: the message, then 0x02 (the last record's delimiter).
    let mut record = plain.to_vec();
    record.push(2);
    let key = aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_128_GCM, &cek).ok()?);
    key.seal_in_place_append_tag(
        aead::Nonce::assume_unique_for_key(nonce),
        aead::Aad::empty(),
        &mut record,
    )
    .ok()?;
    let mut body = Vec::with_capacity(21 + as_public.len() + record.len());
    body.extend_from_slice(salt);
    body.extend_from_slice(&RECORD.to_be_bytes());
    body.push(as_public.len() as u8);
    body.extend_from_slice(as_public);
    body.extend_from_slice(&record);
    Some(body)
}

/// `plain` encrypted for `sub` with a key made for this message alone.
fn encrypt(sub: &Subscription, plain: &[u8]) -> Option<Vec<u8>> {
    if plain.len() > MESSAGE_MAX {
        return None;
    }
    let (ua_public, auth) = sub.parts()?;
    let rng = SystemRandom::new();
    let secret = agreement::EphemeralPrivateKey::generate(&agreement::ECDH_P256, &rng).ok()?;
    let as_public = secret.compute_public_key().ok()?;
    let mut salt = [0u8; 16];
    rng.fill(&mut salt).ok()?;
    let ecdh = agreement::agree_ephemeral(
        secret,
        &agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, &ua_public),
        |s| s.to_vec(),
    )
    .ok()?;
    seal(&ecdh, &ua_public, as_public.as_ref(), &auth, &salt, plain)
}

/// What came of sending one message.
#[derive(Debug, PartialEq)]
enum Sent {
    Done,
    /// The subscription is gone (the service says 404 or 410): forget it.
    Gone,
    Failed(String),
}

/// The agent every message goes through: Windows' own TLS and root certificates, as the updater does.
fn agent() -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .http_status_as_error(false)
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into()
}

fn send(push: &Push, agent: &ureq::Agent, sub: &Subscription, plain: &[u8], now: u64) -> Sent {
    let Some(body) = encrypt(sub, plain) else {
        return Sent::Failed("could not encrypt".into());
    };
    let origin = sub
        .endpoint
        .split('/')
        .take(3)
        .collect::<Vec<_>>()
        .join("/");
    let Some(auth) = push.authorization(&origin, now) else {
        return Sent::Failed("could not sign".into());
    };
    let r = agent
        .post(&sub.endpoint)
        .header("Authorization", &auth)
        .header("Content-Encoding", "aes128gcm")
        .header("Content-Type", "application/octet-stream")
        .header("TTL", &TTL.to_string())
        .header("Urgency", "normal")
        .send(&body[..]);
    match r {
        Ok(resp) => match resp.status().as_u16() {
            200..=299 => Sent::Done,
            404 | 410 => Sent::Gone,
            s => Sent::Failed(format!("{s}")),
        },
        Err(e) => Sent::Failed(e.to_string()),
    }
}

/// The page a notice (as a device shows it, JSON) opens on a phone: the viewer's route for its kind.
fn page_of(shown: &serde_json::Value) -> &'static str {
    match shown["kind"].as_str() {
        Some("altering") => "/#/altering",
        Some("barter") => "/#/shops",
        Some("daily" | "weekly" | "quest") => "/#/quests",
        _ => "/#/settings?tab=notify",
    }
}

/// What the phone's service worker is sent: the notice in its language, and the page a tap opens (a try opens the
/// settings it is tried from, whatever kind it is made as).
fn message_of(shown: &serde_json::Value, tag: &str, test: bool) -> String {
    let text = |k: &str| shown[k].as_str().unwrap_or_default().to_string();
    let url = if test {
        "/#/settings?tab=notify"
    } else {
        page_of(shown)
    };
    serde_json::json!({ "title": text("title"), "body": text("body"), "tag": tag, "url": url })
        .to_string()
}

/// Notices to phones, for those whose rule says so (`Channel::Push`), in the language each phone is set to: not in
/// quiet hours.
pub struct WebPush(pub AppHandle);

impl Sink for WebPush {
    fn channel(&self) -> Channel {
        Channel::Push
    }

    /// To every phone subscribed (or only those of `targets`, the subscriptions not reached before), one after
    /// another: the notices' own thread waits for the services (`Notifier::tick` runs on a thread of its own). A phone
    /// the service says is gone is forgotten, not failed.
    fn deliver(
        &self,
        n: &Notice,
        _devices: &HashMap<String, Device>,
        targets: Option<&[String]>,
    ) -> Result<(), Undelivered> {
        if n.quiet || !n.channels.contains(&Channel::Push) {
            return Ok(());
        }
        let push = self
            .0
            .try_state::<Push>()
            .ok_or_else(|| Undelivered::whole("push not ready"))?;
        let subs: Vec<_> = push
            .subs()
            .into_iter()
            .filter(|(id, _)| targets.is_none_or(|t| t.contains(id)))
            .collect();
        deliver_to(&self.0, &push, subs, n)
    }
}

fn deliver_to(
    app: &AppHandle,
    push: &Push,
    subs: Vec<(String, Subscription)>,
    n: &Notice,
) -> Result<(), Undelivered> {
    if subs.is_empty() {
        return Ok(());
    }
    let json = serde_json::to_string(n).map_err(Undelivered::whole)?;
    let agent = agent();
    let now = crate::notify::unix_now() as u64;
    let mut failed = Undelivered {
        targets: vec![],
        why: String::new(),
    };
    for (id, sub) in subs {
        // The phone's own language, as it is now.
        let message = match serde_json::from_str::<serde_json::Value>(&crate::notice_for(
            app,
            Some(&id),
            &json,
        )) {
            Ok(shown) => message_of(&shown, &format!("mmk-{}", n.id), n.id == 0),
            Err(e) => {
                failed.targets.push(id);
                failed.why = e.to_string();
                continue;
            }
        };
        match send(push, &agent, &sub, message.as_bytes(), now) {
            Sent::Done => {}
            Sent::Gone => {
                crate::log::info(format_args!(
                    "push: {} says a phone is gone: forgotten",
                    sub.service()
                ));
                push.unsubscribe(&id);
            }
            Sent::Failed(e) => {
                failed.why = format!("to {}: {e}", sub.service());
                failed.targets.push(id);
            }
        }
    }
    if failed.targets.is_empty() {
        Ok(())
    } else {
        Err(failed)
    }
}

/// A test message to one device (its own page asks for it), in its language.
pub fn try_device(app: &AppHandle, id: &str) -> Result<(), Msg> {
    let push = app
        .try_state::<Push>()
        .ok_or(Msg::key("err.push.notReady"))?;
    let (_, (sub, _)) = push
        .file
        .lock()
        .subs
        .get_key_value(id)
        .map(|(k, v)| (k.clone(), v.clone()))
        .ok_or(Msg::key("err.push.notEnabled"))?;
    let n = Notice {
        id: 0,
        at: crate::notify::unix_now(),
        character: String::new(),
        subject: crate::notify::Subject::Test,
        quiet: false,
        channels: vec![Channel::Push],
        until: crate::notify::unix_now(),
        failed: vec![],
    };
    let json = serde_json::to_string(&n).map_err(Msg::text)?;
    let shown: serde_json::Value =
        serde_json::from_str(&crate::notice_for(app, Some(id), &json)).map_err(Msg::text)?;
    let message = message_of(&shown, "mmk-test", true);
    match send(
        &push,
        &agent(),
        &sub,
        message.as_bytes(),
        crate::notify::unix_now() as u64,
    ) {
        Sent::Done => Ok(()),
        Sent::Gone => {
            push.unsubscribe(id);
            Err(Msg::key("err.push.expired"))
        }
        Sent::Failed(e) => {
            crate::log::warn(format_args!("push: test to {}: {e}", sub.service()));
            Err(Msg::key("err.push.rejected"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey};

    fn b64(s: &str) -> Vec<u8> {
        B64.decode(s).unwrap()
    }

    /// RFC 8291 appendix A: the message, the keys, the salt and the result as the RFC gives them.
    #[test]
    fn seals_as_rfc_8291_appendix_a() {
        let ua_public = b64(
            "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4",
        );
        let as_public = b64(
            "BP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A8",
        );
        let auth = b64("BTBZMqHH6r4Tts7J_aSIgg");
        let salt: [u8; 16] = b64("DGv6ra1nlYgDCS1FRnbzlw").try_into().unwrap();
        let ecdh = b64("kyrL1jIIOHEzg3sM2ZWRHDRB62YACZhhSlknJ672kSs");
        let body = seal(
            &ecdh,
            &ua_public,
            &as_public,
            &auth,
            &salt,
            b"When I grow up, I want to be a watermelon",
        )
        .unwrap();
        let want = "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN";
        assert_eq!(B64.encode(&body), want);
    }

    /// A browser's side: its key pair, then what it does with a message (decrypting by the same steps).
    struct Phone {
        secret: Option<agreement::EphemeralPrivateKey>,
        public: Vec<u8>,
        auth: [u8; 16],
    }

    impl Phone {
        fn new() -> Self {
            let rng = SystemRandom::new();
            let secret =
                agreement::EphemeralPrivateKey::generate(&agreement::ECDH_P256, &rng).unwrap();
            let public = secret.compute_public_key().unwrap().as_ref().to_vec();
            let mut auth = [0u8; 16];
            rng.fill(&mut auth).unwrap();
            Self {
                secret: Some(secret),
                public,
                auth,
            }
        }

        fn subscription(&self, endpoint: &str) -> Subscription {
            Subscription {
                endpoint: endpoint.into(),
                keys: SubKeys {
                    p256dh: B64.encode(&self.public),
                    auth: B64.encode(self.auth),
                },
            }
        }

        fn open(&mut self, body: &[u8]) -> Vec<u8> {
            let (salt, rs, idlen) = (
                &body[..16],
                u32::from_be_bytes(body[16..20].try_into().unwrap()),
                body[20] as usize,
            );
            assert_eq!(rs, RECORD);
            let as_public = &body[21..21 + idlen];
            let ecdh = agreement::agree_ephemeral(
                self.secret.take().unwrap(),
                &agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, as_public),
                |s| s.to_vec(),
            )
            .unwrap();
            let mut ikm = [0u8; 32];
            expand(
                &hkdf::Salt::new(hkdf::HKDF_SHA256, &self.auth).extract(&ecdh),
                &[b"WebPush: info\0", &self.public, as_public],
                &mut ikm,
            )
            .unwrap();
            let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, salt).extract(&ikm);
            let (mut cek, mut nonce) = ([0u8; 16], [0u8; 12]);
            expand(&prk, &[b"Content-Encoding: aes128gcm\0"], &mut cek).unwrap();
            expand(&prk, &[b"Content-Encoding: nonce\0"], &mut nonce).unwrap();
            let key =
                aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_128_GCM, &cek).unwrap());
            let mut record = body[21 + idlen..].to_vec();
            let plain = key
                .open_in_place(
                    aead::Nonce::assume_unique_for_key(nonce),
                    aead::Aad::empty(),
                    &mut record,
                )
                .unwrap();
            assert_eq!(
                plain.last(),
                Some(&2),
                "the last record ends with its delimiter"
            );
            plain[..plain.len() - 1].to_vec()
        }
    }

    #[test]
    fn a_message_is_for_the_browser_that_subscribed() {
        let mut phone = Phone::new();
        let sub = phone.subscription("https://web.push.apple.com/x");
        let body = encrypt(&sub, "MMK 通知".as_bytes()).unwrap();
        assert_eq!(phone.open(&body), "MMK 通知".as_bytes());
        // Another browser cannot read it.
        let mut other = Phone::new();
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| other.open(&body)));
        assert!(r.is_err());
        // Too long for one record: not sent.
        assert!(encrypt(&sub, &vec![b'x'; MESSAGE_MAX + 1]).is_none());
    }

    #[test]
    fn the_token_is_signed_for_the_service_and_the_key() {
        let rng = SystemRandom::new();
        let pair = pair_of(&new_pkcs8(&rng), &rng).unwrap();
        let jwt = vapid_jwt(&pair, "https://web.push.apple.com", 1_000_000).unwrap();
        let parts: Vec<&str> = jwt.split('.').collect();
        assert_eq!(parts.len(), 3);
        assert_eq!(
            String::from_utf8(b64(parts[0])).unwrap(),
            r#"{"typ":"JWT","alg":"ES256"}"#
        );
        let claims: serde_json::Value = serde_json::from_slice(&b64(parts[1])).unwrap();
        assert_eq!(claims["aud"], "https://web.push.apple.com");
        assert_eq!(claims["exp"], 1_000_000 + TOKEN_SECS);
        assert!(claims["sub"].as_str().unwrap().starts_with("https://"));
        let public = ecdsa::KeyPair::public_key(&pair).as_ref().to_vec();
        let sig = b64(parts[2]);
        assert_eq!(sig.len(), 64);
        let signed = format!("{}.{}", parts[0], parts[1]);
        assert!(
            UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, &public)
                .verify(signed.as_bytes(), &sig)
                .is_ok()
        );
        // Not for another message.
        assert!(
            UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, &public)
                .verify(b"other", &sig)
                .is_err()
        );
    }

    #[test]
    fn a_tap_opens_the_page_of_the_kind_and_a_try_opens_the_settings() {
        let shown =
            |kind: &str| serde_json::json!({ "kind": kind, "title": "標題", "body": "內文" });
        for (kind, page) in [
            ("altering", "/#/altering"),
            ("daily", "/#/quests"),
            ("weekly", "/#/quests"),
            ("quest", "/#/quests"),
            ("barter", "/#/shops"),
        ] {
            let m: serde_json::Value =
                serde_json::from_str(&message_of(&shown(kind), "mmk-3", false)).unwrap();
            assert_eq!(
                (m["url"].as_str(), m["title"].as_str(), m["tag"].as_str()),
                (Some(page), Some("標題"), Some("mmk-3"))
            );
        }
        let m: serde_json::Value =
            serde_json::from_str(&message_of(&shown("altering"), "mmk-test", true)).unwrap();
        assert_eq!(m["url"], "/#/settings?tab=notify");
    }

    #[test]
    fn only_browsers_push_services_with_well_formed_keys_are_taken() {
        let phone = Phone::new();
        for ok in [
            "https://web.push.apple.com/abc",
            "https://fcm.googleapis.com/fcm/send/x",
            "https://updates.push.services.mozilla.com/wpush/v2/x",
            "https://wns2-par02p.notify.windows.com/w/?token=x",
        ] {
            assert!(phone.subscription(ok).valid(), "{ok}");
        }
        for bad in [
            "http://web.push.apple.com/abc",
            "https://127.0.0.1/x",
            "https://localhost/x",
            "https://evil.example/web.push.apple.com",
            "https://web.push.apple.com.evil.example/x",
            "https://user@web.push.apple.com/x",
            "https://push.apple.com/x",
        ] {
            assert!(!phone.subscription(bad).valid(), "{bad}");
        }
        let mut sub = phone.subscription("https://web.push.apple.com/abc");
        sub.keys.auth = B64.encode([0u8; 8]);
        assert!(!sub.valid());
        sub = phone.subscription("https://web.push.apple.com/abc");
        sub.keys.p256dh = B64.encode([4u8; 10]);
        assert!(!sub.valid());
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mmk-push-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d.join("push.json")
    }

    #[test]
    fn the_key_and_subscriptions_are_kept_and_a_lost_key_drops_them() {
        let path = temp("keep");
        let phone = Phone::new();
        let a = Push::load(path.clone(), &crate::fs::Found::default());
        assert!(a.subscribe(
            "phone-1",
            phone.subscription("https://web.push.apple.com/abc"),
            5.0
        ));
        assert!(!a.subscribe(
            "phone-2",
            phone.subscription("https://evil.example/abc"),
            6.0
        ));
        assert!(a.status("phone-1").subscribed);
        assert!(!a.status("phone-2").subscribed);
        // Read again: the same key, the same subscription.
        let b = Push::load(path.clone(), &crate::fs::Found::default());
        assert_eq!(b.key(), a.key());
        assert_eq!(b.status("phone-1").devices, 1);
        b.unsubscribe("phone-1");
        assert_eq!(
            Push::load(path.clone(), &crate::fs::Found::default())
                .status("phone-1")
                .devices,
            0
        );
        // The key is not in the text a log would hold, and a damaged key makes a new one (and forgets the phones).
        b.subscribe(
            "phone-1",
            phone.subscription("https://web.push.apple.com/abc"),
            7.0,
        );
        std::fs::write(&path, br#"{"vapid":"damaged","subs":{}}"#).unwrap();
        let c = Push::load(path.clone(), &crate::fs::Found::default());
        assert_ne!(c.key(), a.key());
        assert_eq!(c.status("phone-1").devices, 0);
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn a_file_that_does_not_read_is_set_aside_and_one_that_cannot_be_opened_is_not_written_over() {
        let path = temp("unread");
        // Of another shape: set aside whole (its key and phones kept there), a new key made and kept.
        std::fs::write(&path, br#"{"vapid":"k"}"#).unwrap();
        let a = Push::load(path.clone(), &crate::fs::Found::default());
        let bad = path.with_file_name("push.json.bad");
        assert_eq!(std::fs::read(&bad).unwrap(), br#"{"vapid":"k"}"#);
        assert_eq!(
            Push::load(path.clone(), &crate::fs::Found::default()).key(),
            a.key()
        );
        // Cannot be opened (a folder in its place): left as it is, though a key is made for this run.
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        let b = Push::load(path.clone(), &crate::fs::Found::default());
        assert!(b.subscribe(
            "phone-1",
            Phone::new().subscription("https://web.push.apple.com/abc"),
            5.0
        ));
        assert!(path.is_dir());
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    /// One that does not read and cannot be set aside keeps its key and phones in place: a new key is made for this
    /// run only, and nothing is written over it (#173 review G1).
    #[test]
    fn one_that_cannot_be_set_aside_is_not_written_over() {
        let path = temp("unmovable");
        std::fs::write(&path, br#"{"vapid":"k"}"#).unwrap();
        crate::fs::take_every_aside_name(&path);
        let push = Push::load(path.clone(), &crate::fs::Found::default());
        assert!(push.subscribe(
            "phone-1",
            Phone::new().subscription("https://web.push.apple.com/abc"),
            5.0
        ));
        assert_eq!(std::fs::read(&path).unwrap(), br#"{"vapid":"k"}"#);
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    /// A push service of our own on a local port: it keeps what it is sent, and answers with `status`.
    fn fake_service(status: u16) -> (String, std::sync::mpsc::Receiver<(String, Vec<u8>)>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/push/abc", listener.local_addr().unwrap());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            let (head, body) = loop {
                let n = s.read(&mut chunk).unwrap();
                buf.extend_from_slice(&chunk[..n]);
                if let Some(at) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&buf[..at]).to_string();
                    let len: usize = head
                        .lines()
                        .find_map(|l| {
                            l.to_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse().unwrap())
                        })
                        .unwrap_or(0);
                    while buf.len() < at + 4 + len {
                        let n = s.read(&mut chunk).unwrap();
                        buf.extend_from_slice(&chunk[..n]);
                    }
                    break (head, buf[at + 4..at + 4 + len].to_vec());
                }
            };
            tx.send((head, body)).unwrap();
            write!(
                s,
                "HTTP/1.1 {status} X\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
            )
            .unwrap();
        });
        (url, rx)
    }

    #[test]
    fn a_message_goes_to_the_service_signed_and_encrypted_and_a_gone_phone_is_told() {
        let path = temp("send");
        let push = Push::load(path.clone(), &crate::fs::Found::default());
        let public = push.public.clone();
        let mut phone = Phone::new();
        let (url, got) = fake_service(201);
        let sent = send(
            &push,
            &agent(),
            &phone.subscription(&url),
            br#"{"title":"MMK"}"#,
            2_000_000,
        );
        assert_eq!(sent, Sent::Done);
        let (head, body) = got.recv_timeout(Duration::from_secs(5)).unwrap();
        let header = |name: &str| {
            head.lines().find_map(|l| {
                l.to_lowercase()
                    .strip_prefix(&format!("{name}:"))
                    .map(|v| v.trim().to_string())
            })
        };
        assert_eq!(header("content-encoding").as_deref(), Some("aes128gcm"));
        assert_eq!(header("ttl").as_deref(), Some("3600"));
        // `vapid t=<token>, k=<our public key>`: the token verifies against that key, for the service's origin.
        let auth = head
            .lines()
            .find_map(|l| {
                l.strip_prefix("authorization: ")
                    .or_else(|| l.strip_prefix("Authorization: "))
            })
            .unwrap()
            .to_string();
        let (t, k) = auth
            .strip_prefix("vapid t=")
            .unwrap()
            .split_once(", k=")
            .unwrap();
        assert_eq!(b64(k), public);
        let jwt: Vec<&str> = t.split('.').collect();
        let claims: serde_json::Value = serde_json::from_slice(&b64(jwt[1])).unwrap();
        assert_eq!(
            claims["aud"],
            url.split('/').take(3).collect::<Vec<_>>().join("/")
        );
        assert!(
            UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, &public)
                .verify(format!("{}.{}", jwt[0], jwt[1]).as_bytes(), &b64(jwt[2]))
                .is_ok()
        );
        assert_eq!(phone.open(&body), br#"{"title":"MMK"}"#);
        // 410 and 404: the subscription is gone; any other answer is a failure that is kept to try again.
        for (status, want) in [
            (410, Sent::Gone),
            (404, Sent::Gone),
            (500, Sent::Failed("500".into())),
        ] {
            let (url, _got) = fake_service(status);
            assert_eq!(
                send(
                    &push,
                    &agent(),
                    &Phone::new().subscription(&url),
                    b"x",
                    2_000_000
                ),
                want
            );
        }
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }
}
