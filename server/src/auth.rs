//! Who is asking. As a Home Assistant App, only Home Assistant's ingress proxy may reach us and it
//! tells us the signed-in person. Standalone, people sign in with their Home Assistant account.
use crate::app::{App, Session, User};
use crate::config::Mode;
use crate::error::ApiError;
use axum::extract::{ConnectInfo, FromRequestParts, Query, State};
use axum::http::request::Parts;
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Redirect, Response};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

const COOKIE: &str = "rfm_session";

impl FromRequestParts<Arc<App>> for User {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self, Self::Rejection> {
        // Home Assistant automations, through the companion integration, use the App's private key,
        // and may only do everyday file work (see svc::service_may).
        if let Some(key) = parts.headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")) {
            let ok = crate::svc::same(key.trim(), &app.service_token.lock().unwrap());
            if !ok {
                return Err(ApiError::new(StatusCode::UNAUTHORIZED, "That key is not right. Copy it again from the App's Settings."));
            }
            if !crate::svc::service_may(&parts.method, parts.uri.path()) {
                return Err(ApiError::forbidden("Automations can't do that."));
            }
            return Ok(crate::svc::service_user());
        }
        // Development builds only: a pretend person, so the screens can be tried without Home Assistant.
        #[cfg(debug_assertions)]
        if let Ok(who) = std::env::var("RFM_DEV_USER") {
            let admin = who != "guest";
            return Ok(User { id: format!("dev-{who}"), name: who, admin, token: None, username: Some("dev".into()) });
        }
        match app.cfg.mode {
            Mode::App => {
                let peer = parts.extensions.get::<ConnectInfo<SocketAddr>>().map(|c| c.0.ip().to_string()).unwrap_or_default();
                if peer != app.cfg.ingress_peer {
                    return Err(ApiError::forbidden("Open Roost File Manager from the Home Assistant sidebar."));
                }
                let h = &parts.headers;
                let id = h.get("x-remote-user-id").and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
                if id.is_empty() {
                    return Err(ApiError::forbidden("Home Assistant did not say who you are. Open it from the sidebar."));
                }
                let display = h.get("x-remote-user-display-name").and_then(|v| v.to_str().ok()).map(String::from);
                let uname = h.get("x-remote-user-name").and_then(|v| v.to_str().ok()).map(String::from);
                let users = app.ha.users(None).await.unwrap_or_default();
                let found = users.iter().find(|u| u.id == id);
                Ok(User {
                    name: display.or_else(|| found.map(|u| u.name.clone())).unwrap_or_else(|| "Someone".into()),
                    admin: found.map(|u| u.admin).unwrap_or(false),
                    username: uname.or_else(|| found.and_then(|u| u.username.clone())),
                    token: None,
                    id,
                })
            }
            Mode::Standalone => {
                let sid = cookie(&parts.headers, COOKIE).ok_or_else(|| ApiError::new(StatusCode::UNAUTHORIZED, "Please sign in."))?;
                let (user, refresh, public, needs_refresh) = {
                    let mut m = app.sessions.lock().unwrap();
                    m.retain(|_, s| s.expires > Instant::now());
                    let s = m.get(&sid).ok_or_else(|| ApiError::new(StatusCode::UNAUTHORIZED, "Please sign in again."))?;
                    (s.user.clone(), s.refresh.clone(), s.public.clone(), s.access_until <= Instant::now() + Duration::from_secs(60))
                };
                if !needs_refresh {
                    return Ok(user);
                }
                let (token, secs) = app.ha.refresh(&public, &refresh).await.map_err(|_| ApiError::new(StatusCode::UNAUTHORIZED, "Please sign in again."))?;
                let mut m = app.sessions.lock().unwrap();
                if let Some(s) = m.get_mut(&sid) {
                    s.user.token = Some(token);
                    s.access_until = Instant::now() + Duration::from_secs(secs);
                    return Ok(s.user.clone());
                }
                Err(ApiError::new(StatusCode::UNAUTHORIZED, "Please sign in again."))
            }
        }
    }
}

fn cookie(h: &HeaderMap, name: &str) -> Option<String> {
    h.get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(';')).find_map(|kv| {
        let (k, v) = kv.trim().split_once('=')?;
        (k == name).then(|| v.to_string())
    })
}

/// Changes must carry our own header. Browsers never add it on their own for other sites,
/// so a page elsewhere cannot make someone's browser change their files.
pub async fn csrf_guard(req: axum::extract::Request, next: Next) -> Response {
    let safe = matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    if !safe && req.uri().path().starts_with("/api/") && req.headers().get("x-roost").map(|v| v != "1").unwrap_or(true) {
        return ApiError::forbidden("This request was blocked for safety.").into_response();
    }
    next.run(req).await
}

/// Requests the server couldn't read (broken JSON and the like) get a plain message in the
/// usual shape, not the web library's technical text.
pub async fn plain_errors(req: axum::extract::Request, next: Next) -> Response {
    let api = req.uri().path().starts_with("/api/");
    let res = next.run(req).await;
    let text = res.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).map(|v| v.starts_with("text/plain")).unwrap_or(false);
    if api && text && matches!(res.status(), StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY | StatusCode::UNSUPPORTED_MEDIA_TYPE | StatusCode::PAYLOAD_TOO_LARGE | StatusCode::METHOD_NOT_ALLOWED) {
        let msg = if res.status() == StatusCode::PAYLOAD_TOO_LARGE { "Too much text." } else { "Something in that request wasn't right. Please try again." };
        return ApiError::new(res.status(), msg).into_response();
    }
    res
}

/// Security headers on every answer.
pub async fn headers(req: axum::extract::Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert("x-content-type-options", "nosniff".parse().unwrap());
    h.insert("referrer-policy", "no-referrer".parse().unwrap());
    if !h.contains_key("content-security-policy") {
        h.insert(
            "content-security-policy",
            "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' blob: data:; media-src 'self' blob:; \
             font-src 'self'; connect-src 'self'; worker-src 'self' blob:; object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'self'"
                .parse()
                .unwrap(),
        );
    }
    h.insert("cross-origin-opener-policy", "same-origin".parse().unwrap());
    if !h.contains_key(header::CACHE_CONTROL) {
        h.insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    }
    res
}

// ---------- standalone sign-in ----------

/// The address people opened this app at. RFM_PUBLIC_URL wins; without it, the address in the browser's
/// request is used (only its scheme and host:port, checked to be a plain host name or IP address).
pub fn public_base(app: &App, h: &axum::http::HeaderMap) -> Option<String> {
    if let Some(p) = app.cfg.public_url.clone() {
        return Some(p);
    }
    let host = h.get("x-forwarded-host").or_else(|| h.get(axum::http::header::HOST))?.to_str().ok()?.split(',').next()?.trim().to_string();
    let ok = !host.is_empty() && host.len() <= 255 && host.chars().all(|c| c.is_ascii_alphanumeric() || ".-:[]".contains(c));
    if !ok {
        return None;
    }
    let proto = h.get("x-forwarded-proto").and_then(|v| v.to_str().ok()).map(|v| v.split(',').next().unwrap_or("").trim().to_lowercase());
    let proto = if proto.as_deref() == Some("https") { "https" } else { "http" };
    Some(format!("{proto}://{host}"))
}

pub async fn login(State(app): State<Arc<App>>, h: axum::http::HeaderMap) -> Response {
    let Some(public) = public_base(&app, &h) else {
        return (StatusCode::BAD_REQUEST, "Set RFM_PUBLIC_URL to the address you open this app at.").into_response();
    };
    let state = crate::util::random_id(18);
    {
        let mut s = app.oauth_states.lock().unwrap();
        s.retain(|_, (t, _)| t.elapsed() < Duration::from_secs(600));
        s.insert(state.clone(), (Instant::now(), public.clone()));
    }
    Redirect::to(&app.ha.authorize_url(&public, &state)).into_response()
}

#[derive(serde::Deserialize)]
pub struct Callback {
    code: String,
    state: String,
}

pub async fn callback(State(app): State<Arc<App>>, Query(q): Query<Callback>) -> Response {
    let Some((_, public)) = app.oauth_states.lock().unwrap().remove(&q.state) else {
        return (StatusCode::BAD_REQUEST, "This sign-in link has expired. Please try again.").into_response();
    };
    let Ok((access, refresh, secs)) = app.ha.exchange_code(&public, &q.code).await else {
        return (StatusCode::BAD_REQUEST, "Home Assistant did not accept the sign-in.").into_response();
    };
    let Ok(me) = app.ha.current_user(&access).await else {
        return (StatusCode::BAD_REQUEST, "Could not read who signed in.").into_response();
    };
    let sid = crate::util::random_id(32);
    app.sessions.lock().unwrap().insert(
        sid.clone(),
        Session {
            user: User { id: me.id, name: me.name, admin: me.admin, token: Some(access), username: None },
            refresh,
            public: public.clone(),
            access_until: Instant::now() + Duration::from_secs(secs),
            expires: Instant::now() + Duration::from_secs(12 * 3600),
        },
    );
    let secure = if public.starts_with("https://") { "; Secure" } else { "" };
    let mut res = Redirect::to("./").into_response();
    res.headers_mut().insert(
        header::SET_COOKIE,
        format!("{COOKIE}={sid}; Path=/; HttpOnly; SameSite=Lax; Max-Age=43200{secure}").parse().unwrap(),
    );
    res
}

pub async fn logout(State(app): State<Arc<App>>, h: HeaderMap) -> Response {
    if let Some(sid) = cookie(&h, COOKIE) {
        app.sessions.lock().unwrap().remove(&sid);
    }
    let mut res = Redirect::to("./").into_response();
    res.headers_mut().insert(header::SET_COOKIE, format!("{COOKIE}=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0").parse().unwrap());
    res
}
