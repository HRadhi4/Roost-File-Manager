//! Save a file from a web link straight into a folder.
//! The App sits inside the home network, so a link must never make it reach things in there (the router, Home
//! Assistant's own services, other computers): only addresses on the public internet are allowed, checked for the
//! name's real address when connecting and again at every redirect.
use crate::app::{App, User};
use crate::error::{ApiError, ApiResult};
use crate::jobs::Job;
use crate::settings::Level;
use crate::util;
use anyhow::{anyhow, bail, Result};
use axum::extract::State;
use axum::Json;
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::Write;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

/// Is this address on the public internet?
pub fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => {
            let o = a.octets();
            !(a.is_private() || a.is_loopback() || a.is_link_local() || a.is_broadcast() || a.is_documentation() || a.is_unspecified() || a.is_multicast()
                || o[0] == 0 || o[0] >= 240
                || (o[0] == 100 && (64..128).contains(&o[1])) // carrier networks and Tailscale
                || (o[0] == 192 && o[1] == 0 && o[2] == 0)
                || (o[0] == 198 && (o[1] == 18 || o[1] == 19)))
        }
        IpAddr::V6(a) => {
            // Addresses that carry an IPv4 one inside are judged by that one.
            if let Some(v4) = inner_v4(a) {
                return public(IpAddr::V4(v4));
            }
            // Only the global range (2000::/3), without the documentation part.
            let s = a.segments();
            (s[0] & 0xe000) == 0x2000 && !(s[0] == 0x2001 && s[1] == 0x0db8)
        }
    }
}

fn inner_v4(a: Ipv6Addr) -> Option<std::net::Ipv4Addr> {
    let s = a.segments();
    let last = || std::net::Ipv4Addr::from((u32::from(s[6]) << 16) | u32::from(s[7]));
    if let Some(v) = a.to_ipv4_mapped() {
        return Some(v);
    }
    // 64:ff9b::/96 (NAT64) and 2002::/16 (6to4)
    if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return Some(last());
    }
    if s[0] == 0x2002 {
        return Some(std::net::Ipv4Addr::from((u32::from(s[1]) << 16) | u32::from(s[2])));
    }
    None
}

/// Only in development builds: lets the tests use a small web server on this computer.
fn tests_allow_home() -> bool {
    cfg!(debug_assertions) && std::env::var("RFM_FETCH_HOME").is_ok_and(|v| v == "test")
}

/// Devices at home can also have public IPv6 addresses. They share the start of this computer's own one.
fn own_network(ip: IpAddr, table: &str) -> bool {
    let IpAddr::V6(a) = ip else { return false };
    table.lines().filter_map(|l| l.split_whitespace().next()).filter(|h| h.len() == 32).filter_map(|h| u128::from_str_radix(h, 16).ok()).map(Ipv6Addr::from).any(|mine| public(IpAddr::V6(mine)) && mine.segments()[..3] == a.segments()[..3])
}

/// May a link lead to this address?
fn allowed(ip: IpAddr) -> bool {
    public(ip) && !own_network(ip, &std::fs::read_to_string("/proc/net/if_inet6").unwrap_or_default())
}

const HOME: &str = "Links to devices on your own network can't be used here. Connect it in Network instead.";

/// http or https, with a name or a public address, and no sign-in details inside the link.
pub fn check_url(u: &reqwest::Url) -> Result<(), &'static str> {
    if !matches!(u.scheme(), "http" | "https") {
        return Err("Only links that start with http:// or https:// can be saved.");
    }
    if !u.username().is_empty() || u.password().is_some() {
        return Err("Links with a user name or password in them can't be used.");
    }
    if tests_allow_home() {
        return Ok(());
    }
    let host = u.host_str().unwrap_or("").trim_matches(|c| c == '[' || c == ']').trim_end_matches('.').to_lowercase();
    if let Ok(ip) = host.parse::<IpAddr>() {
        return if allowed(ip) { Ok(()) } else { Err(HOME) };
    }
    if host.is_empty() || !host.contains('.') || [".local", ".localhost", ".internal", ".lan", ".home", ".home.arpa"].iter().any(|e| host.ends_with(e)) {
        return Err(HOME);
    }
    Ok(())
}

/// Looks names up and keeps only public addresses, so what was checked is what gets connected to.
struct PublicOnly;
impl reqwest::dns::Resolve for PublicOnly {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        Box::pin(async move {
            let all: Vec<SocketAddr> = tokio::net::lookup_host((name.as_str(), 0)).await?.filter(|a| tests_allow_home() || allowed(a.ip())).collect();
            if all.is_empty() {
                return Err(HOME.into());
            }
            Ok(Box::new(all.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// A name for the file: what the site calls it, or the end of the link, made safe.
pub fn name_for(disposition: &str, url: &reqwest::Url, content_type: &str) -> String {
    let given = disposition.split(';').map(str::trim).find_map(|p| {
        let (k, v) = p.split_once('=')?;
        match k.trim().to_lowercase().as_str() {
            "filename*" => {
                let v = v.trim().trim_matches('"');
                let v = v.splitn(3, '\'').nth(2).unwrap_or(v);
                urlencoding::decode(v).ok().map(|s| s.into_owned())
            }
            _ => None,
        }
    }).or_else(|| disposition.split(';').map(str::trim).find_map(|p| {
        let (k, v) = p.split_once('=')?;
        (k.trim().eq_ignore_ascii_case("filename")).then(|| v.trim().trim_matches('"').to_string())
    }));
    let raw = given.filter(|s| !s.is_empty()).or_else(|| {
        let last = url.path_segments()?.rfind(|s| !s.is_empty())?;
        urlencoding::decode(last).ok().map(|s| s.into_owned())
    }).unwrap_or_default();
    // Only the last part of any path, without anything a name can't hold.
    let mut name: String = raw.rsplit(['/', '\\']).next().unwrap_or("").chars().filter(|c| !c.is_control() && !matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|')).collect();
    name = name.trim().trim_start_matches('.').trim().to_string();
    while name.len() > 180 {
        name.pop();
    }
    if name.is_empty() || crate::app::check_new_name(&name).is_err() {
        name = "download".into();
    }
    if !name.contains('.') {
        let kind = content_type.split(';').next().unwrap_or("").trim();
        let ext = match kind {
            "image/jpeg" => "jpg",
            "text/html" => "html",
            "text/plain" => "txt",
            _ => mime_guess::get_mime_extensions_str(kind).and_then(|e| e.first().copied()).unwrap_or(""),
        };
        if !ext.is_empty() {
            name = format!("{name}.{ext}");
        }
    }
    name
}

#[derive(Deserialize)]
pub struct FetchQ {
    url: String,
    dest: String,
}

pub async fn start(State(app): State<Arc<App>>, user: User, Json(q): Json<FetchQ>) -> ApiResult<Json<Value>> {
    let dest = app.check(&user, &q.dest, Level::Upload)?;
    if !dest.full.is_dir() {
        return Err(ApiError::bad("Choose a folder to put them in."));
    }
    let mut link = q.url.trim().to_string();
    if !link.contains("://") {
        link = format!("https://{link}");
    }
    let url = reqwest::Url::parse(&link).map_err(|_| ApiError::bad("That doesn't look like a link. Copy it from the browser's address line."))?;
    check_url(&url).map_err(ApiError::bad)?;
    let rt = tokio::runtime::Handle::current();
    let (app2, who) = (app.clone(), user.clone());
    let shown = format!("{}{}", url.host_str().unwrap_or(""), url.path());
    let job = app.jobs.start("fetch", &user.id, &format!("Saving from {}", url.host_str().unwrap_or("the web")), move |job| {
        let v = rt.block_on(download(&app2, &who, url, &dest, job))?;
        Ok(Some(json!({"path": v, "dest": dest.vpath()})))
    });
    app.log(&user, "save from link", &q.dest, &shown.chars().take(300).collect::<String>());
    Ok(Json(json!({"job": job.id})))
}

async fn download(app: &App, user: &User, url: reqwest::Url, dest: &crate::app::Resolved, job: &Job) -> Result<String> {
    let http = reqwest::Client::builder()
        .no_proxy()
        .dns_resolver(Arc::new(PublicOnly))
        .redirect(reqwest::redirect::Policy::custom(|a| {
            if a.previous().len() > 8 {
                return a.error("too many redirects");
            }
            match check_url(a.url()) {
                Ok(()) => a.follow(),
                Err(e) => a.error(e),
            }
        }))
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(60))
        .user_agent(concat!("RoostFileManager/", env!("CARGO_PKG_VERSION")))
        .build()?;
    let res = http.get(url).send().await.map_err(|e| {
        // The useful reason is usually the innermost one.
        let mut why: &dyn std::error::Error = &e;
        while let Some(s) = why.source() {
            why = s;
        }
        let text = why.to_string();
        anyhow!(ApiError::bad(if text.contains(HOME) { HOME.to_string() } else if e.is_timeout() { "The site took too long to answer.".into() } else { "That site couldn't be reached. Check the link.".into() }))
    })?;
    if !res.status().is_success() {
        let c = res.status().as_u16();
        bail!(ApiError::bad(match c {
            401 | 403 => "The site doesn't let this file be downloaded without signing in.".to_string(),
            404 | 410 => "There is nothing at that link any more.".to_string(),
            _ => "The site answered with an error.".to_string(),
        }));
    }
    let head = |k: &str| res.headers().get(k).map(|v| String::from_utf8_lossy(v.as_bytes()).to_string()).unwrap_or_default();
    let name = name_for(&head("content-disposition"), res.url(), &head("content-type"));
    let (free, _) = util::disk_space(&dest.full);
    // Some room stays free, so a download can never fill the drive Home Assistant needs.
    let room = if free > 0 { free.saturating_sub(300_000_000) } else { u64::MAX };
    let size = res.content_length().unwrap_or(0);
    if size > room {
        bail!(ApiError::bad("There isn't enough free space for this file."));
    }
    job.add_total(size.max(1));
    job.set_current(&name);
    let tmp = dest.full.join(format!(".rfm-part-{}", util::random_id(6)));
    let got = async {
        let mut w = std::fs::File::create(&tmp)?;
        let mut done = 0u64;
        let mut body = res.bytes_stream();
        while let Some(piece) = body.next().await {
            job.checkpoint()?;
            let piece = piece.map_err(|_| anyhow!(ApiError::bad("The download stopped before it was complete. Try again.")))?;
            done += piece.len() as u64;
            // Several downloads may run at once, so the drive is looked at again on the way.
            let full = done / 50_000_000 != (done - piece.len() as u64) / 50_000_000 && matches!(util::disk_space(&dest.full).0, 1..300_000_000);
            if done > room || full {
                bail!(ApiError::bad("There isn't enough free space for this file."));
            }
            w.write_all(&piece)?;
            job.add_done(piece.len() as u64);
        }
        if size > 0 && done < size {
            bail!(ApiError::bad("The download stopped before it was complete. Try again."));
        }
        w.sync_all()?;
        // The name is checked like any new file, and never lands on one that is there.
        let r = app.check(user, &format!("{}/{}", dest.vpath(), name), Level::Upload)?;
        let to = util::free_name(&dest.full, &r.name());
        std::fs::rename(&tmp, &to)?;
        Ok(format!("{}/{}", dest.vpath(), to.file_name().unwrap_or_default().to_string_lossy()))
    }
    .await;
    if got.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    got
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_public_internet() {
        for bad in ["10.0.0.1", "192.168.1.1", "172.30.32.2", "127.0.0.1", "169.254.169.254", "100.100.1.1", "0.0.0.0", "224.0.0.1", "255.255.255.255", "::1", "fe80::1", "fd00::1", "::ffff:192.168.1.1", "64:ff9b::c0a8:101", "2002:c0a8:101::1", "::"] {
            assert!(!public(bad.parse().unwrap()), "{bad}");
        }
        for ok in ["1.1.1.1", "140.82.121.3", "2606:4700::1111", "::ffff:1.1.1.1"] {
            assert!(public(ok.parse().unwrap()), "{ok}");
        }
        let u = |s: &str| check_url(&reqwest::Url::parse(s).unwrap());
        for bad in ["ftp://a.com/x", "file:///etc/passwd", "http://localhost/x", "http://supervisor/core", "http://homeassistant.local:8123", "http://2130706433/", "http://0x7f.1/", "http://[::1]/", "https://me:pw@a.com/x", "http://127.0.0.1./"] {
            assert!(u(bad).is_err(), "{bad}");
        }
        assert!(u("https://example.com/a.pdf").is_ok());
    }
    #[test]
    fn devices_at_home_with_public_ipv6_are_refused() {
        let t = "20010db8000000000000000000000001 02 40 00 80 eth0\n2a0212340056780002155dfffe001122 02 40 00 80 eth0\nfe800000000000000000000000000001 02 40 20 80 eth0\n";
        assert!(own_network("2a02:1234:56:7800::5".parse().unwrap(), t));
        assert!(!own_network("2606:4700::1111".parse().unwrap(), t));
        assert!(!own_network("1.1.1.1".parse().unwrap(), t));
    }
    #[test]
    fn names_are_safe() {
        let n = |d: &str, u: &str, t: &str| name_for(d, &reqwest::Url::parse(u).unwrap(), t);
        assert_eq!(n("attachment; filename=\"plan.pdf\"", "https://a.com/x", ""), "plan.pdf");
        assert_eq!(n("attachment; filename=x.txt; filename*=UTF-8''%D8%AE%D8%B7%D8%A9.pdf", "https://a.com/x", ""), "خطة.pdf");
        assert_eq!(n("attachment; filename=\"../../etc/passwd\"", "https://a.com/x", ""), "passwd");
        assert_eq!(n("", "https://a.com/files/My%20photo.jpg?x=1", ""), "My photo.jpg");
        assert_eq!(n("", "https://a.com/", "text/html; charset=utf-8"), "download.html");
        assert_eq!(n("", "https://a.com/photo", "image/jpeg"), "photo.jpg");
        assert_eq!(n("attachment; filename=\".bashrc\"", "https://a.com/", ""), "bashrc");
    }
}
