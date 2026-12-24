//! Roost File Manager: a friendly, safe file manager for Home Assistant.
mod admin;
mod app;
mod archive;
mod backup;
mod smb;
mod auth;
mod bin;
mod config;
mod drawing;
mod video;
mod editor;
mod error;
mod fsops;
mod ftp;
mod ha;
mod imgedit;
mod jobs;
mod net;
mod peek;
mod albums;
mod fetch;
mod replace;
mod card;
mod cast;
mod cleanup;
mod photos;
mod tags;
mod logs;
mod rules;
mod search;
mod serve;
mod settings;
mod share;
mod store;
mod svc;
mod text;
mod upload;
mod util;

use app::App;
use axum::extract::DefaultBodyLimit;
use axum::http::{header, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::Router;
use std::net::SocketAddr;
use std::sync::Arc;

#[derive(rust_embed::RustEmbed)]
#[folder = "../web/dist"]
struct Web;

async fn static_file(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    match Web::get(path) {
        Some(f) => {
            let mime = f.metadata.mimetype().to_string();
            let cache = cache_rule(path);
            ([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, cache.to_string())], f.data.into_owned()).into_response()
        }
        None => (StatusCode::NOT_FOUND, "Not found").into_response(),
    }
}

/// How long a browser may keep a screen file. Only files whose name changes with their content
/// (app-7KD2Q9.js) are kept for a year; fonts for a week; everything else is checked every time,
/// so an update always shows its new screens.
fn cache_rule(path: &str) -> &'static str {
    let name = path.rsplit('/').next().unwrap_or(path);
    let stem = name.split('.').next().unwrap_or("");
    let hashed = stem.rsplit_once('-').is_some_and(|(_, h)| h.len() == 8 && h.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()));
    if hashed {
        "public, max-age=31536000, immutable"
    } else if path.starts_with("fonts/") || path.starts_with("map/") {
        "public, max-age=604800"
    } else {
        "no-cache"
    }
}

#[cfg(test)]
mod cache_tests {
    #[test]
    fn only_named_by_content_is_kept_long() {
        assert_eq!(super::cache_rule("app-SC6R775Y.js"), "public, max-age=31536000, immutable");
        assert_eq!(super::cache_rule("chunks/ar-4LQZ2ABC.js"), "public, max-age=31536000, immutable");
        assert_eq!(super::cache_rule("app.js"), "no-cache");
        assert_eq!(super::cache_rule("index.html"), "no-cache");
        assert_eq!(super::cache_rule("pdf.worker.min.mjs"), "no-cache");
        assert_eq!(super::cache_rule("favicon.svg"), "no-cache");
        assert_eq!(super::cache_rule("fonts/inter-latin-400-normal.woff2"), "public, max-age=604800");
    }
}

fn api(app: Arc<App>) -> Router {
    Router::new()
        .route("/api/me", get(fsops::me))
        .route("/api/list", get(fsops::list))
        // "entry": addresses with "stat" in them are often blocked by ad blockers, which broke Recent and the viewer.
        .route("/api/entry", get(fsops::stat))
        .route("/api/mkdir", post(fsops::mkdir))
        .route("/api/newfile", post(fsops::newfile))
        .route("/api/rename", post(fsops::rename))
        .route("/api/rename_many", post(fsops::rename_many))
        .route("/api/delete", post(fsops::delete))
        .route("/api/conflicts", post(fsops::conflicts))
        .route("/api/transfer", post(fsops::transfer))
        .route("/api/transfer/undo", post(fsops::undo_transfer))
        .route("/api/download", get(fsops::download))
        .route("/api/raw", get(fsops::raw))
        .route("/api/thumb", get(fsops::thumb))
        .route("/api/unlock", post(fsops::unlock))
        .route("/api/prefs", get(fsops::get_prefs).post(fsops::set_prefs))
        .route("/api/recent", post(fsops::add_recent))
        .route("/api/jobs", get(fsops::job_list))
        .route("/api/jobs/{id}", get(fsops::job_status).post(fsops::job_action))
        .route("/api/bin", get(bin::list))
        .route("/api/bin/restore", post(bin::restore))
        .route("/api/bin/empty", post(bin::empty))
        .route("/api/upload/start", post(upload::start))
        .route("/api/upload/{id}", get(upload::status).put(upload::chunk).delete(upload::cancel))
        .route("/api/upload/{id}/finish", post(upload::finish))
        .route("/api/peek", post(peek::open))
        .route("/api/backup/compare", post(backup::compare_job))
        .route("/api/backup/restore", post(backup::restore_job))
        .route("/api/photos", get(photos::list))
        .route("/api/tags", get(tags::list).post(tags::save))
        .route("/api/tags/set", post(tags::set))
        .route("/api/tags/{id}", get(tags::files).delete(tags::remove))
        .route("/api/albums", get(albums::list).post(albums::save))
        .route("/api/albums/{id}", get(albums::files).delete(albums::remove))
        .route("/api/albums/{id}/items", post(albums::set))
        .route("/api/fetch", post(fetch::start))
        .route("/api/replace/find", post(replace::find))
        .route("/api/replace/apply", post(replace::apply))
        .route("/api/replace/undo", post(replace::undo))
        .route("/api/cleanup", post(cleanup::look))
        .route("/api/log", get(logs::read))
        .route("/api/archive/list", post(archive::list))
        .route("/api/archive/extract", post(archive::extract_job))
        .route("/api/archive/create", post(archive::create_job))
        .route("/api/text", get(editor::read).post(editor::save))
        .route("/api/text/check", post(editor::check))
        .route("/api/text/versions", get(editor::versions))
        .route("/api/text/version", get(editor::version))
        .route("/api/entities", get(editor::entities))
        .route("/api/editor/ha-check", post(editor::ha_check))
        .route("/api/editor/reload", post(editor::ha_reload))
        .route("/api/editor/template", post(editor::ha_template))
        .route("/api/editor/actions", get(editor::ha_actions))
        .route("/api/editor/secrets", get(editor::secret_names))
        .route("/api/search", get(search::search))
        .route("/api/storage", get(search::storage))
        .route("/api/collection", get(search::collection))
        .route("/api/storage/kinds", get(search::storage_kinds))
        .route("/api/svc/info", get(svc::info))
        .route("/api/svc/sensors", get(svc::sensors))
        .route("/api/svc/events", get(svc::events))
        .route("/api/svc/clean", post(svc::clean))
        .route("/api/svc/card", get(card::look))
        .route("/api/svc/card/pic", get(card::pic))
        .route("/api/svc/token", get(svc::token).post(svc::new_token))
        .route("/api/rules", get(rules::list).post(rules::save))
        .route("/api/rules/preview", post(rules::preview))
        .route("/api/rules/{id}", delete(rules::remove))
        .route("/api/rules/{id}/run", post(rules::run))
        .route("/api/duplicates", post(search::duplicates))
        .route("/api/image/info", get(imgedit::info))
        .route("/api/image/edit", post(imgedit::edit))
        .route("/api/dwg_preview", get(admin::dwg_preview))
        .route("/api/dwg_dxf", get(drawing::dwg_dxf))
        .route("/api/video/info", get(video::info))
        .route("/api/video/stream", get(video::stream))
        .route("/api/video/subs", get(video::subs))
        .route("/api/video/sub", get(video::sub))
        .route("/api/video/still", get(video::still))
        .route("/api/net", get(net::list_places).post(net::save_place))
        .route("/api/net/test", post(net::test_place))
        .route("/api/net/copy", post(net::remote_copy))
        .route("/api/net/{id}", delete(net::delete_place))
        .route("/api/net/{id}/list", get(net::remote_list))
        .route("/api/net/{id}/get", post(net::remote_get))
        .route("/api/net/{id}/put", post(net::remote_put))
        .route("/api/net/{id}/act", post(net::remote_act))
        .route("/api/shares", get(share::list).post(share::create))
        .route("/api/shares/{id}", delete(share::stop))
        .route("/api/cast", get(cast::players).post(cast::play))
        .route("/api/cast/stop", post(cast::stop))
        .route("/api/cast/link", post(cast::link))
        .route("/api/svc/cast/{ticket}", get(cast::fetch))
        .route("/api/svc/share/{token}", get(share::via_page).post(share::via_download))
        .route("/api/svc/share/{token}/file", get(share::via_file))
        .route("/api/svc/share/{token}/thumb", get(share::via_thumb))
        .route("/api/ftp", get(ftp::info).post(ftp::save))
        .route("/api/settings", get(admin::get_settings).post(admin::set_settings))
        .route("/api/activity", get(admin::activity))
        .layer(DefaultBodyLimit::max(upload::CHUNK_MAX + 1024 * 1024))
        .with_state(app)
}

fn public_shares(app: Arc<App>) -> Router {
    Router::new().route("/s/{token}", get(share::public_page).post(share::public_download)).route("/s/{token}/file", get(share::public_file)).route("/s/{token}/thumb", get(share::public_thumb)).with_state(app)
}

#[allow(deprecated)]
#[tokio::main]
async fn main() {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::new(std::env::var("RFM_LOG").unwrap_or_else(|_| "info".into()))).init();
    let _ = rustls::crypto::ring::default_provider().install_default();
    let mut cfg = config::Config::from_env();
    if cfg.mode == config::Mode::Standalone && !cfg.ha_url_set {
        match config::find_home_assistant().await {
            Some(u) => { tracing::info!(url = %u, "found Home Assistant"); cfg.ha_url = u; }
            None => tracing::warn!("Home Assistant not found by itself: set RFM_HA_URL"),
        }
    }
    for r in &cfg.roots {
        tracing::info!(place = %r.label, path = %r.path.display(), writable = r.writable, "place");
    }
    let _ = std::fs::create_dir_all(&cfg.data);
    tracing::info!(mode = ?cfg.mode, roots = cfg.roots.len(), "Roost File Manager {}", env!("CARGO_PKG_VERSION"));
    let app = Arc::new(App::new(cfg.clone()));
    peek::tidy(&app, true);

    // Tidy up now and every hour: old bin items, half-finished temporary files.
    {
        let app = app.clone();
        tokio::spawn(async move {
            loop {
                let a = app.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    bin::purge_old(&a);
                    peek::tidy(&a, false);
                    if let Ok(rd) = std::fs::read_dir(a.data("tmp")) {
                        for e in rd.flatten() {
                            if e.metadata().and_then(|m| m.modified()).map(|t| t.elapsed().unwrap_or_default().as_secs() > 3600).unwrap_or(false) {
                                let _ = std::fs::remove_file(e.path());
                            }
                        }
                    }
                })
                .await;
                tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
            }
        });
    }

    // Rules that run on a timer: checked every five minutes.
    {
        let app = app.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(300)).await;
                rules::run_due(&app);
            }
        });
    }
    // New files in watched folders, and telling Home Assistant the App is here.
    svc::watch(app.clone());
    tokio::spawn(ftp::apply(app.clone()));
    if cfg.mode == config::Mode::App {
        tokio::spawn(svc::announce(app.clone()));
    }

    let mut router = api(app.clone()).fallback(static_file);
    if cfg.mode == config::Mode::Standalone {
        let auth_routes = Router::new()
            .route("/auth/login", get(auth::login))
            .route("/auth/callback", get(auth::callback))
            .route("/auth/logout", get(auth::logout))
            .with_state(app.clone());
        router = router.merge(auth_routes).merge(public_shares(app.clone()));
    }
    let router = router
        .layer(axum::middleware::from_fn(auth::plain_errors))
        .layer(axum::middleware::from_fn(auth::csrf_guard))
        .layer(axum::middleware::from_fn(auth::headers));

    // Share links get their own port when switched on (the App's main port is only reachable
    // through Home Assistant).
    if let Some(port) = cfg.share_port {
        let r = public_shares(app.clone()).layer(axum::middleware::from_fn(auth::headers));
        tokio::spawn(async move {
            let addr = SocketAddr::from(([0, 0, 0, 0], port));
            if let Ok(l) = tokio::net::TcpListener::bind(addr).await {
                tracing::info!("share links on port {port}");
                let _ = axum::serve(l, r.into_make_service_with_connect_info::<SocketAddr>()).await;
            }
        });
    }

    let addr = SocketAddr::from(([0, 0, 0, 0], cfg.port));
    let listener = tokio::net::TcpListener::bind(addr).await.expect("port in use");
    tracing::info!("listening on {addr}");
    axum::serve(listener, router.into_make_service_with_connect_info::<SocketAddr>()).await.expect("server");
}
