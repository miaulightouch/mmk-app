pub(crate) mod push;
use crate::{combat, meter::query::CombatReader};
use axum::{
    Json, Router,
    extract::{Request, State},
    http::StatusCode as Code,
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use axum_server::{Handle, tls_rustls::RustlsConfig};
use serde_json::{Value, json};
use std::{
    net::SocketAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use tauri::{AppHandle, Manager};

#[derive(Default)]
pub struct Service {
    epoch: std::sync::atomic::AtomicU64,
    running: Mutex<Option<Active>>,
}
struct Active {
    handle: Handle<SocketAddr>,
    site: Site,
    host: String,
    generation: u64,
    character: Option<(std::time::Instant, String)>,
}
#[derive(Clone)]
struct Site {
    app: AppHandle,
    key: String,
    push: Option<Arc<push::Push>>,
    admin: bool,
    valid: Arc<AtomicBool>,
    archives: Arc<crate::history::Share>,
    url: String,
}
impl Drop for Active {
    fn drop(&mut self) {
        self.site.valid.store(false, Ordering::Release);
        self.handle.shutdown();
    }
}
fn authorize(token: Option<&str>, expected: &str) -> bool {
    token.is_some_and(|s| {
        !expected.is_empty()
            && s.len() == expected.len()
            && s.bytes()
                .zip(expected.bytes())
                .fold(0u8, |diff, (a, b)| diff | (a ^ b))
                == 0
    })
}
async fn guard(State(site): State<Site>, req: Request, next: Next) -> Response {
    let path = req.uri().path();
    let asset = path == "/sw.js" || path.starts_with("/assets/") && !path.contains("..") && !path.contains('%');
    let token = req
        .uri()
        .query()
        .and_then(|s| s.strip_prefix("token="))
        .or_else(|| {
            req.headers()
                .get("authorization")?
                .to_str()
                .ok()?
                .strip_prefix("Bearer ")
        });
    let mut response =
        if !site.valid.load(Ordering::Acquire) || (!asset && !authorize(token, &site.key)) {
            Code::UNAUTHORIZED.into_response()
        } else {
            next.run(req).await
        };
    // A slow read may outlive the share that admitted the request.
    if !site.valid.load(Ordering::Acquire) {
        response = Code::UNAUTHORIZED.into_response();
    }
    let headers = response.headers_mut();
    headers.insert("cache-control", "no-store".parse().unwrap());
    headers.insert("referrer-policy", "no-referrer".parse().unwrap());
    headers.insert("content-security-policy","default-src 'self'; frame-ancestors 'none'; img-src data: 'self'; style-src 'self' 'unsafe-inline'; object-src 'none'".parse().unwrap());
    headers.insert("x-content-type-options", "nosniff".parse().unwrap());
    response
}
async fn assets(State(site): State<Site>, uri: axum::http::Uri) -> Response {
    let path = if uri.path() == "/" {
        "index.html"
    } else {
        uri.path().trim_start_matches('/')
    };
    match site.app.asset_resolver().get(path.to_owned()) {
        Some(asset) => (
            [("content-type", asset.mime_type().to_string())],
            asset.bytes().to_vec(),
        )
            .into_response(),
        None => Code::NOT_FOUND.into_response(),
    }
}
async fn api(State(site): State<Site>, Json(args): Json<Value>) -> Result<Json<Value>, Code> {
    let app = &site.app;
    let reader = app.state::<Arc<CombatReader>>();
    let bad = Code::BAD_REQUEST;
    let val = |key: &str| args[key].as_str().map(str::to_owned).ok_or(bad);
    let err = |_| Code::CONFLICT;
    let value = match val("cmd")?.as_str() {
        "push_key" => json!(site.push.as_ref().filter(|p| p.has_room()).ok_or(bad)?.public()),
        "push_update" => json!(site.push.as_ref().ok_or(bad)?
            .update(&val("endpoint")?, &val("op")?).ok_or(bad)?),
        "snapshot" => {
            json!({"admin":site.admin,"character":app.state::<Service>().running.lock().unwrap().as_ref().filter(|s|Arc::ptr_eq(&s.site.valid,&site.valid)).and_then(|s|s.character.as_ref()).filter(|(time,_)|time.elapsed().as_secs()<5).map(|(_,data)|data)})
        }
        "content_query" => {
            let bytes: Vec<u8> =
                serde_json::from_value(args["request"].clone()).map_err(|_| bad)?;
            let request = content_request(&bytes)?;
            json!(
                crate::sidecar::commands::core_request(request, None, app.state(), app.state())
                    .await
                    .map_err(|_| bad)?
            )
        }
        "combat_current" => json!(combat::combat_current(reader).map_err(err)?),
        "combat_query" => {
            let request = serde_json::from_value(args["request"].clone()).map_err(|_| bad)?;
            json!(combat::read_page(app.clone(), reader, request, Some(site.archives))
                .await
                .map_err(err)?)
        }
        "combat_hit" => {
            let reader = reader.inner().clone();
            let target = serde_json::from_value(args["target"].clone()).map_err(|_| bad)?;
            let id = val("hitId")?.parse().map_err(|_| bad)?;
            let version = val("version")?.parse().map_err(|_| bad)?;
            let playback = serde_json::from_value(args).map_err(|_| bad)?;
            let detail = tauri::async_runtime::spawn_blocking(move || {
                reader.hit_in(target, id, version, playback, Some(&site.archives))
            })
            .await
            .map_err(|_| Code::CONFLICT)?
            .map_err(err)?;
            json!(detail)
        }
        "guild_accounts" => {
            let Some(db) = app.try_state::<crate::history::History>() else {
                return Ok(Json(json!([])));
            };
            let db = db.inner().clone();
            let accounts =
                tauri::async_runtime::spawn_blocking(move || site.archives.guild_accounts(&db))
                    .await
                    .map_err(|_| Code::CONFLICT)?
                    .map_err(|_| Code::CONFLICT)?;
            json!(accounts)
        }
        "guild_page" => {
            let request = serde_json::from_value(args["request"].clone()).map_err(|_| bad)?;
            let db = app
                .try_state::<crate::history::History>()
                .ok_or(Code::CONFLICT)?
                .inner()
                .clone();
            let page =
                tauri::async_runtime::spawn_blocking(move || site.archives.guild_page(&db, request))
                    .await
                    .map_err(|_| Code::CONFLICT)?
                    .map_err(|_| Code::CONFLICT)?;
            json!(page)
        }
        "history_list" => {
            let Some(db) = app.try_state::<crate::history::History>() else {
                return Ok(Json(json!([])));
            };
            let db = db.inner().clone();
            let rows = tauri::async_runtime::spawn_blocking(move || site.archives.entries(&db))
                .await
                .map_err(|_| Code::CONFLICT)?
                .map_err(|_| Code::CONFLICT)?;
            json!(rows)
        }
        "settings_read" => json!(combat::settings_read(app.state()).await.map_err(|_| bad)?),
        "settings_apply" if site.admin => json!(
            combat::settings_apply(
                app.state(),
                app.state(),
                args["values"].clone(),
                args["baseline"].clone()
            )
            .await
            .map_err(|_| bad)?
        ),
        _ => return Err(Code::FORBIDDEN),
    };
    Ok(Json(value))
}
fn content_request(bytes: &[u8]) -> Result<Vec<u8>, Code> {
    use mmk_proto::v1::{Request, request::Body};
    use prost::Message;
    if bytes.len() > 16384 {
        return Err(Code::PAYLOAD_TOO_LARGE);
    }
    let req = Request::decode(bytes).map_err(|_| Code::BAD_REQUEST)?;
    if !matches!(req.body, Some(Body::Content(_))) {
        return Err(Code::FORBIDDEN);
    }
    Ok(req.encode_to_vec())
}
#[test]
fn remote_never_controls_capture() {
    use mmk_proto::v1::{Request, request::Body};
    use prost::Message;
    for body in [
        Body::Stop(Default::default()),
        Body::Configure(Default::default()),
        Body::ListDevices(Default::default()),
        Body::TestDevice(Default::default()),
    ] {
        assert_eq!(
            content_request(
                &Request {
                    id: 0,
                    body: Some(body)
                }
                .encode_to_vec()
            ),
            Err(Code::FORBIDDEN)
        )
    }
    let bytes = Request {
        id: 0,
        body: Some(Body::Content(Default::default())),
    }
    .encode_to_vec();
    assert_eq!(content_request(&bytes), Ok(bytes));
}
fn routes(site: Site) -> Router {
    Router::new()
        .route("/", get(assets))
        .route("/sw.js", get(assets))
        .route("/assets/{*path}", get(assets))
        .route("/api", post(api))
        .layer(middleware::from_fn_with_state(site.clone(), guard))
        .with_state(site)
}
#[tauri::command]
pub fn remote_active(service: tauri::State<Service>) -> u64 {
    service
        .running
        .lock()
        .unwrap()
        .as_ref()
        .map_or(0, |s| s.generation)
}
#[tauri::command]
pub fn remote_publish(service: tauri::State<Service>, character: String, generation: u64) {
    if let Some(s) = service
        .running
        .lock()
        .unwrap()
        .as_mut()
        .filter(|s| s.generation == generation)
    {
        s.character = Some((std::time::Instant::now(), character));
    }
}
#[tauri::command]
pub fn remote_info(service: tauri::State<Service>) -> Value {
    let guard = service.running.lock().unwrap();
    if let Some(active) = guard
        .as_ref()
        .filter(|v| v.site.valid.load(Ordering::Acquire))
    {
        let site = &active.site;
        let svg = qrcode::QrCode::new(site.url.as_bytes())
            .map(|q| q.render::<qrcode::render::svg::Color>().build())
            .unwrap_or_default();
        return json!({"url":site.url,"qr":svg,"admin":site.admin,"host":active.host});
    }
    Value::Null
}
#[derive(serde::Deserialize)]
pub struct Options {
    address: SocketAddr,
    host: String,
    cert: String,
    key: String,
    admin: bool,
}
#[tauri::command]
pub async fn remote_configure(app: AppHandle, options: Option<Options>) -> Result<(), String> {
    let ticket = app.state::<Service>().epoch.fetch_add(1, Ordering::AcqRel) + 1;
    configure(app, options, ticket).await
}
async fn configure(app: AppHandle, options: Option<Options>, ticket: u64) -> Result<(), String> {
    let service = app.state::<Service>();
    let Some(options) = options else {
        let mut state = service.running.lock().unwrap();
        if service.epoch.load(Ordering::Acquire) == ticket {
            state.take();
        }
        return Ok(());
    };
    let host = if options.host.is_empty() {
        options.address.ip().to_string()
    } else {
        options.host
    };
    if options.address.port() == 0
        || !host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-".contains(&c))
    {
        return Err("invalidAddress".into());
    }
    let _ = rustls::crypto::ring::default_provider().install_default();
    let tls = if options.cert.is_empty() && options.key.is_empty() {
        None
    } else {
        Some(
            RustlsConfig::from_pem_file(options.cert, options.key)
                .await
                .map_err(|_| "invalidCertificate")?,
        )
    };
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| "keyFailed")?;
    let key = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let url = format!(
        "{}://{host}:{}/?token={key}",
        if tls.is_some() { "https" } else { "http" },
        options.address.port()
    );
    let site = Site {
        app: app.clone(),
        key,
        admin: options.admin,
        push: push::Push::new().map(Arc::new),
        valid: Arc::new(AtomicBool::new(true)),
        archives: Default::default(),
        url,
    };
    let handle = Handle::new();
    let listener = std::net::TcpListener::bind(options.address).map_err(|_| "listenFailed")?;
    listener.set_nonblocking(true).map_err(|_| "listenFailed")?;
    let mut state = service.running.lock().unwrap();
    if service.epoch.load(Ordering::Acquire) != ticket {
        return Err("cancelled".into());
    }
    let server = routes(site.clone()).into_make_service();

    *state = Some(Active {
        site: site.clone(),
        generation: ticket,
        character: None,
        handle: handle.clone(),
        host,
    });
    tauri::async_runtime::spawn(async move {
        if let Some(tls) = tls {
            if let Ok(s) = axum_server::from_tcp_rustls(listener, tls) {
                let _ = s.handle(handle).serve(server).await;
            }
        } else if let Ok(s) = axum_server::from_tcp(listener) {
            let _ = s.handle(handle).serve(server).await;
        }
        site.valid.store(false, Ordering::Release);
    });
    Ok(())
}

pub fn toggle(app: &AppHandle, on: bool) {
    let app = app.clone();
    let service = app.state::<Service>();
    let ticket = service.epoch.fetch_add(1, Ordering::AcqRel) + 1;
    if !on {
        service.running.lock().unwrap().take();

        return;
    }
    if on && remote_active(app.state()) != 0 {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let _ = configure(
            app,
            on.then(|| Options {
                address: ([127, 0, 0, 1], 8910).into(),
                host: String::new(),
                cert: String::new(),
                key: String::new(),
                admin: false,
            }),
            ticket,
        )
        .await;
    });
}
#[test]
fn token_scope() {
    assert!(!authorize(None, "abc"));
    assert!(!authorize(Some(""), ""));
    assert!(!authorize(Some("abc&token=abc"), "abc"));
    assert!(!authorize(Some("abc"), "abd"));
    assert!(authorize(Some("abc"), "abc"));
}
