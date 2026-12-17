use super::Service;
use crate::desktop::notification::Outcome;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use ring::{
    rand::SystemRandom,
    signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair},
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::Manager;

pub(super) struct Push {
    key: EcdsaKeyPair,
    subscriptions: Mutex<Vec<Arc<reqwest::Url>>>,
}

fn endpoint(raw: &str) -> Option<reqwest::Url> {
    if raw.len() > 4096 {
        return None;
    }
    let url = reqwest::Url::parse(raw).ok()?;
    let host = url.host_str()?;
    let allowed = matches!(
        host,
        "fcm.googleapis.com" | "updates.push.services.mozilla.com" | "web.push.apple.com"
    ) || host.ends_with(".notify.windows.com");
    (allowed
        && url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && url.path().len() > 1)
        .then_some(url)
}

impl Push {
    pub(super) fn new() -> Option<Self> {
        let rng = SystemRandom::new();
        let alg = &ECDSA_P256_SHA256_FIXED_SIGNING;
        let doc = EcdsaKeyPair::generate_pkcs8(alg, &rng).ok()?;
        Some(Self {
            key: EcdsaKeyPair::from_pkcs8(alg, doc.as_ref(), &rng).ok()?,
            subscriptions: Mutex::default(),
        })
    }
    pub(super) fn has_room(&self) -> bool {
        self.subscriptions.lock().unwrap().len() < 16
    }
    pub(super) fn public(&self) -> String {
        B64.encode(self.key.public_key().as_ref())
    }
    pub(super) fn update(&self, raw: &str, op: &str) -> Option<bool> {
        let url = endpoint(raw)?;
        let mut list = self.subscriptions.lock().unwrap();
        let known = list.iter().any(|s| **s == url);
        match op {
            "status" => return Some(known),
            "remove" => list.retain(|s| **s != url),
            "add" if !known && list.len() < 16 => list.push(Arc::new(url)),
            "add" if known => (),
            _ => return None,
        }
        Some(op == "add")
    }
    fn authorization(&self, url: &reqwest::Url) -> Option<String> {
        let exp = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs() + 3600;
        let claims = serde_json::json!({"aud":url.origin().ascii_serialization(),"exp":exp,"sub":"https://github.com/mmk-project/mmk-app"});
        let input = format!(
            "{}.{}",
            B64.encode(br#"{"typ":"JWT","alg":"ES256"}"#),
            B64.encode(claims.to_string())
        );
        let sig = self.key.sign(&SystemRandom::new(), input.as_bytes()).ok()?;
        Some(format!(
            "vapid t={input}.{}, k={}",
            B64.encode(sig.as_ref()),
            self.public()
        ))
    }
    async fn send<F, Fut>(&self, valid: &AtomicBool, allowed: impl Fn() -> bool, post: F)
    where
        F: Fn(reqwest::Url, String) -> Fut,
        Fut: std::future::Future<Output = Option<u16>>,
    {
        let list = self.subscriptions.lock().unwrap().clone();
        for url in list {
            if !valid.load(Ordering::Acquire) {
                break;
            }
            let Some(auth) = self.authorization(&url) else {
                continue;
            };
            if !allowed() || !valid.load(Ordering::Acquire) {
                break;
            }
            if !self
                .subscriptions
                .lock()
                .unwrap()
                .iter()
                .any(|s| Arc::ptr_eq(s, &url))
            {
                continue;
            }
            if matches!(post((*url).clone(), auth).await, Some(404 | 410)) {
                self.subscriptions
                    .lock()
                    .unwrap()
                    .retain(|s| !Arc::ptr_eq(s, &url));
            }
        }
    }
}

pub(crate) fn submit(
    app: &tauri::AppHandle,
    ticket: Option<crate::meter::work::Ticket>,
) -> Outcome {
    let service = app.state::<Service>();
    let running = service.running.lock().unwrap();
    let Some(active) = running.as_ref() else {
        return Outcome::Unavailable;
    };
    let Some(push) = active.site.push.clone() else {
        return Outcome::Unavailable;
    };
    if push.subscriptions.lock().unwrap().is_empty() {
        return Outcome::Unavailable;
    }
    let valid = active.site.valid.clone();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let Ok(client) = reqwest::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(5))
            .build()
        else {
            return;
        };
        // No payload. The worker renders a local message without game data.
        push.send(
            &valid,
            || crate::desktop::reminders::mobile_allowed(&app, ticket.as_ref()),
            |url, auth| {
                let request = client
                    .post(url)
                    .header("Authorization", auth)
                    .header("TTL", "30")
                    .header("Content-Length", "0");
                async move { Some(request.send().await.ok()?.status().as_u16()) }
            },
        )
        .await;
    });
    Outcome::Submitted
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn delayed_first_device_rechecks_before_second() {
        let p = Push::new().unwrap();
        for endpoint in [
            "https://fcm.googleapis.com/first",
            "https://fcm.googleapis.com/second",
        ] {
            p.update(endpoint, "add").unwrap();
        }
        let valid = AtomicBool::new(true);
        let allowed = AtomicBool::new(true);
        let calls = std::sync::atomic::AtomicUsize::new(0);
        tokio::runtime::Runtime::new().unwrap().block_on(p.send(
            &valid,
            || allowed.load(Ordering::Acquire),
            |_, _| async {
                calls.fetch_add(1, Ordering::Relaxed);
                tokio::task::yield_now().await;
                allowed.store(false, Ordering::Release);
                Some(201)
            },
        ));
        assert_eq!(calls.load(Ordering::Relaxed), 1);
    }
    #[test]
    fn readded_device_during_check_does_not_receive_old_batch() {
        let p = Push::new().unwrap();
        let url = "https://fcm.googleapis.com/reused";
        p.update(url, "add").unwrap();
        tokio::runtime::Runtime::new().unwrap().block_on(p.send(
            &AtomicBool::new(true),
            || {
                p.update(url, "remove").unwrap();
                p.update(url, "add").unwrap();
                true
            },
            |_, _| async { panic!("stale device") },
        ));
        assert_eq!(p.update(url, "status"), Some(true));
    }
    #[test]
    fn existing_device_is_idempotent_at_capacity() {
        let p = Push::new().unwrap();
        for i in 0..16 {
            p.update(&format!("https://fcm.googleapis.com/{i}"), "add")
                .unwrap();
        }
        assert!(!p.has_room());
        assert_eq!(
            p.update("https://fcm.googleapis.com/0", "status"),
            Some(true)
        );
        assert_eq!(p.update("https://fcm.googleapis.com/0", "add"), Some(true));
        assert_eq!(p.update("https://fcm.googleapis.com/16", "add"), None);
    }
    #[test]
    fn scoped_subscription() {
        let p = Push::new().unwrap();
        for bad in [
            "http://fcm.googleapis.com/test",
            "https://fcm.googleapis.com.invalid/test",
            "https://localhost/test",
            "https://fcm.googleapis.com:8080/test",
        ] {
            assert_eq!(p.update(bad, "add"), None);
        }
        let url = "https://fcm.googleapis.com/test";
        for _ in 0..2 {
            assert_eq!(p.update(url, "add"), Some(true))
        }
        assert_eq!(p.subscriptions.lock().unwrap().len(), 1);
        let valid = AtomicBool::new(false);
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(p.send(&valid, || true, |_, _| async { panic!("disabled") }));
        valid.store(true, Ordering::Release);
        let public = p.key.public_key().as_ref();
        rt.block_on(p.send(
            &valid,
            || true,
            |_, auth| async move {
                let token = auth
                    .strip_prefix("vapid t=")
                    .unwrap()
                    .split(',')
                    .next()
                    .unwrap();
                let (input, sig) = token.rsplit_once('.').unwrap();
                ring::signature::UnparsedPublicKey::new(
                    &ring::signature::ECDSA_P256_SHA256_FIXED,
                    public,
                )
                .verify(input.as_bytes(), &B64.decode(sig).unwrap())
                .unwrap();
                Some(410)
            },
        ));
        assert_eq!(p.update(url, "status"), Some(false));
        p.update(url, "add").unwrap();
        assert_eq!(p.update(url, "remove"), Some(false));
        assert_eq!(p.update(url, "status"), Some(false));
    }
}
