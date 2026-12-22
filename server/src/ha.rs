//! Talking to Home Assistant: who the people are, the device list for the editor,
//! notifications, and checking a password again before a protected file opens.
use crate::config::{Config, Mode};
use anyhow::{anyhow, Context, Result};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio_tungstenite::tungstenite::Message;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HaUser {
    pub id: String,
    pub name: String,
    pub username: Option<String>,
    pub admin: bool,
    pub active: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Entity {
    pub id: String,
    pub name: String,
    /// Its state right now, with the unit when there is one ("21.5 °C").
    pub state: String,
}

pub enum PasswordCheck {
    Ok,
    Wrong,
    NeedsCode { flow_id: String },
}

pub struct Ha {
    http: reqwest::Client,
    mode: Mode,
    base: String,
    service_token: Option<String>,
    users: Mutex<Option<(Instant, Vec<HaUser>)>>,
    states: Mutex<Option<(Instant, Vec<Entity>)>>,
    services: Mutex<Option<(Instant, Vec<String>)>>,
    service_info: Mutex<Option<(Instant, Value)>>,
}

impl Ha {
    pub fn new(cfg: &Config) -> Ha {
        let token = cfg.supervisor_token.clone().or_else(|| std::env::var("RFM_HA_TOKEN").ok().filter(|t| !t.is_empty()));
        Ha {
            http: reqwest::Client::builder().timeout(Duration::from_secs(15)).build().expect("http client"),
            mode: cfg.mode.clone(),
            base: cfg.ha_url.clone(),
            service_token: token,
            users: Mutex::new(None),
            states: Mutex::new(None),
            services: Mutex::new(None),
            service_info: Mutex::new(None),
        }
    }

    /// Home Assistant's own address for signing in (the Supervisor proxy only passes the API).
    fn auth_base(&self) -> String {
        match self.mode {
            Mode::App => std::env::var("RFM_HA_DIRECT").unwrap_or_else(|_| "http://homeassistant:8123".into()),
            Mode::Standalone => self.base.clone(),
        }
    }

    fn ws_url(&self) -> String {
        let b = self.base.replacen("http://", "ws://", 1).replacen("https://", "wss://", 1);
        match self.mode {
            Mode::App => format!("{b}/websocket"),
            Mode::Standalone => format!("{b}/api/websocket"),
        }
    }

    async fn ws_call(&self, token: &str, msg: Value) -> Result<Value> {
        let (mut ws, _) = tokio::time::timeout(Duration::from_secs(10), tokio_tungstenite::connect_async(self.ws_url()))
            .await
            .context("Home Assistant did not answer")??;
        let first = ws.next().await.ok_or_else(|| anyhow!("no hello"))??;
        let _ = first;
        ws.send(Message::text(json!({"type": "auth", "access_token": token}).to_string())).await?;
        let auth: Value = match ws.next().await.ok_or_else(|| anyhow!("no auth reply"))?? {
            Message::Text(t) => serde_json::from_str(t.as_str())?,
            _ => return Err(anyhow!("odd auth reply")),
        };
        if auth["type"] != "auth_ok" {
            return Err(anyhow!("Home Assistant refused the token"));
        }
        let mut m = msg;
        m["id"] = json!(1);
        ws.send(Message::text(m.to_string())).await?;
        while let Some(frame) = ws.next().await {
            if let Message::Text(t) = frame? {
                let v: Value = serde_json::from_str(t.as_str())?;
                if v["id"] == 1 && v["type"] == "result" {
                    let _ = ws.close(None).await;
                    if v["success"] == true {
                        return Ok(v["result"].clone());
                    }
                    return Err(anyhow!("Home Assistant: {}", v["error"]["message"]));
                }
            }
        }
        Err(anyhow!("Home Assistant closed the connection"))
    }

    /// Ask over Home Assistant's live connection (dashboards are only reachable there).
    pub async fn ask(&self, msg: Value, token: Option<&str>) -> Result<Value> {
        let token = token.map(String::from).or_else(|| self.service_token.clone()).ok_or_else(|| anyhow!("no token"))?;
        tokio::time::timeout(Duration::from_secs(30), self.ws_call(&token, msg)).await.context("Home Assistant did not answer")?
    }

    /// The integrations that are running right now.
    pub async fn components(&self, token: Option<&str>) -> Result<std::collections::HashSet<String>> {
        let token = token.map(String::from).or_else(|| self.service_token.clone()).ok_or_else(|| anyhow!("no token"))?;
        let v: Value = self.http.get(self.api_url("config")).bearer_auth(token).send().await?.error_for_status()?.json().await?;
        let list: std::collections::HashSet<String> = v["components"].as_array().into_iter().flatten().filter_map(|c| c.as_str()).map(|c| c.split('.').next_back().unwrap_or(c).to_string()).collect();
        // An empty answer isn't "nothing runs".
        if list.is_empty() { Err(anyhow!("no list")) } else { Ok(list) }
    }

    fn parse_users(v: &Value) -> Vec<HaUser> {
        v.as_array()
            .map(|a| {
                a.iter()
                    .filter(|u| u["system_generated"] != true)
                    .map(|u| HaUser {
                        id: u["id"].as_str().unwrap_or_default().to_string(),
                        name: u["name"].as_str().unwrap_or_default().to_string(),
                        username: u["username"].as_str().map(String::from),
                        admin: u["group_ids"].as_array().map(|g| g.iter().any(|x| x == "system-admin")).unwrap_or(false)
                            || u["is_owner"] == true,
                        active: u["is_active"] != false,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Everyone with a Home Assistant account (cached for a minute).
    pub async fn users(&self, token: Option<&str>) -> Result<Vec<HaUser>> {
        if let Some((at, list)) = self.users.lock().unwrap().as_ref() {
            if at.elapsed() < Duration::from_secs(60) {
                return Ok(list.clone());
            }
        }
        let token = token.map(String::from).or_else(|| self.service_token.clone()).ok_or_else(|| anyhow!("no token"))?;
        let list = Self::parse_users(&self.ws_call(&token, json!({"type": "config/auth/list"})).await?);
        *self.users.lock().unwrap() = Some((Instant::now(), list.clone()));
        Ok(list)
    }

    /// The signed-in person behind a user token (standalone sign-in).
    pub async fn current_user(&self, token: &str) -> Result<HaUser> {
        let v = self.ws_call(token, json!({"type": "auth/current_user"})).await?;
        Ok(HaUser {
            id: v["id"].as_str().unwrap_or_default().to_string(),
            name: v["name"].as_str().unwrap_or_default().to_string(),
            username: None,
            admin: v["is_admin"] == true || v["is_owner"] == true,
            active: true,
        })
    }

    fn api_url(&self, path: &str) -> String {
        format!("{}/api/{}", self.base, path.trim_start_matches('/'))
    }

    /// Every device and helper, for suggestions in the code editor (cached 30 seconds).
    /// Every action name Home Assistant knows ("light.turn_on"), kept for five minutes.
    pub async fn services(&self, token: Option<&str>) -> Result<Vec<String>> {
        if let Some((at, list)) = self.services.lock().unwrap().as_ref() {
            if at.elapsed() < Duration::from_secs(300) {
                return Ok(list.clone());
            }
        }
        let token = token.map(String::from).or_else(|| self.service_token.clone()).ok_or_else(|| anyhow!("no token"))?;
        let v: Value = self.http.get(self.api_url("services")).bearer_auth(token).send().await?.error_for_status()?.json().await?;
        let mut list = Vec::new();
        for d in v.as_array().into_iter().flatten() {
            let Some(domain) = d["domain"].as_str() else { continue };
            for name in d["services"].as_object().into_iter().flat_map(|o| o.keys()) {
                list.push(format!("{domain}.{name}"));
            }
        }
        list.sort();
        *self.services.lock().unwrap() = Some((Instant::now(), list.clone()));
        Ok(list)
    }

    /// TVs and speakers that can be told to play a file and are reachable now, screens first.
    pub async fn players(&self, token: Option<&str>) -> Result<Vec<Value>> {
        let token = token.map(String::from).or_else(|| self.service_token.clone()).ok_or_else(|| anyhow!("no token"))?;
        let v: Value = self.http.get(self.api_url("states")).bearer_auth(token).send().await?.error_for_status()?.json().await?;
        let mut out: Vec<(bool, String, Value)> = v.as_array().into_iter().flatten().filter_map(|s| {
            let id = s["entity_id"].as_str().filter(|i| i.starts_with("media_player."))?;
            let a = &s["attributes"];
            // 512: "can play a given file".
            if a["supported_features"].as_u64().unwrap_or(0) & 512 == 0 || matches!(s["state"].as_str(), Some("unavailable" | "unknown") | None) {
                return None;
            }
            let name = a["friendly_name"].as_str().unwrap_or(id).to_string();
            let tv = a["device_class"] == "tv" || format!("{id} {name}").to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| matches!(w, "tv" | "television" | "chromecast" | "appletv" | "display" | "hub"));
            Some((!tv, name.to_lowercase(), json!({"id": id, "name": name, "tv": tv})))
        }).collect();
        out.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        Ok(out.into_iter().map(|x| x.2).collect())
    }

    pub async fn entities(&self, token: Option<&str>) -> Result<Vec<Entity>> {
        if let Some((at, list)) = self.states.lock().unwrap().as_ref() {
            if at.elapsed() < Duration::from_secs(30) {
                return Ok(list.clone());
            }
        }
        let token = token.map(String::from).or_else(|| self.service_token.clone()).ok_or_else(|| anyhow!("no token"))?;
        let v: Value = self.http.get(self.api_url("states")).bearer_auth(token).send().await?.error_for_status()?.json().await?;
        let list: Vec<Entity> = v
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|s| {
                        let id = s["entity_id"].as_str()?.to_string();
                        let name = s["attributes"]["friendly_name"].as_str().unwrap_or(&id).to_string();
                        let mut state: String = s["state"].as_str().unwrap_or("").chars().take(60).collect();
                        if let Some(u) = s["attributes"]["unit_of_measurement"].as_str() {
                            state = format!("{state} {u}");
                        }
                        Some(Entity { id, name, state })
                    })
                    .collect()
            })
            .unwrap_or_default();
        *self.states.lock().unwrap() = Some((Instant::now(), list.clone()));
        Ok(list)
    }

    /// A notification inside Home Assistant (shows on phones with the companion app too).
    pub async fn notify(&self, title: &str, message: &str) {
        let Some(token) = self.service_token.clone() else { return };
        let _ = self
            .http
            .post(self.api_url("services/persistent_notification/create"))
            .bearer_auth(token)
            .json(&json!({"title": title, "message": message}))
            .send()
            .await;
    }

    /// Ask Home Assistant to do something (e.g. play a sound on a speaker).
    pub async fn call_service(&self, domain: &str, service: &str, data: Value, token: Option<&str>) -> Result<()> {
        let token = token.map(String::from).or_else(|| self.service_token.clone()).ok_or_else(|| anyhow!("no token"))?;
        self.http.post(self.api_url(&format!("services/{domain}/{service}"))).bearer_auth(token).json(&data).send().await?.error_for_status()?;
        Ok(())
    }

    /// Ask Home Assistant something and get its answer (POST, JSON in and out). Used by the code editor to
    /// check the configuration and to show what a template gives.
    pub async fn api_post(&self, path: &str, body: Value, token: Option<&str>) -> Result<Value> {
        let token = token.map(String::from).or_else(|| self.service_token.clone()).ok_or_else(|| anyhow!("no token"))?;
        let r = self.http.post(self.api_url(path)).bearer_auth(token).json(&body).timeout(Duration::from_secs(90)).send().await?;
        let status = r.status();
        let text = r.text().await?;
        if !status.is_success() {
            // Home Assistant's own words (e.g. a template error) are the useful part.
            let msg = serde_json::from_str::<Value>(&text).ok().and_then(|v| v["message"].as_str().map(String::from)).unwrap_or(text);
            return Err(anyhow!("{}", msg.chars().take(600).collect::<String>()));
        }
        Ok(serde_json::from_str(&text).unwrap_or(Value::String(text)))
    }

    /// Every action with what it does and the settings it takes, for the editor's suggestions (five minutes).
    pub async fn service_details(&self, token: Option<&str>) -> Result<Value> {
        if let Some((at, v)) = self.service_info.lock().unwrap().as_ref() {
            if at.elapsed() < Duration::from_secs(300) {
                return Ok(v.clone());
            }
        }
        let token = token.map(String::from).or_else(|| self.service_token.clone()).ok_or_else(|| anyhow!("no token"))?;
        let v: Value = self.http.get(self.api_url("services")).bearer_auth(token).send().await?.error_for_status()?.json().await?;
        let mut out = serde_json::Map::new();
        for d in v.as_array().into_iter().flatten() {
            let Some(domain) = d["domain"].as_str() else { continue };
            for (name, sv) in d["services"].as_object().into_iter().flatten() {
                let fields: serde_json::Map<String, Value> = sv["fields"].as_object().into_iter().flatten()
                    .filter(|(_, f)| f.is_object())
                    .map(|(k, f)| (k.clone(), json!({"name": f["name"], "description": f["description"], "required": f["required"] == true, "example": f["example"]})))
                    .collect();
                out.insert(format!("{domain}.{name}"), json!({"name": sv["name"], "description": sv["description"], "fields": fields}));
            }
        }
        let v = Value::Object(out);
        *self.service_info.lock().unwrap() = Some((Instant::now(), v.clone()));
        Ok(v)
    }

    /// Check a person's Home Assistant password with Home Assistant itself.
    pub async fn check_password(&self, username: &str, password: &str) -> Result<PasswordCheck> {
        let base = self.auth_base();
        let client_id = format!("{base}/");
        let start: Value = self
            .http
            .post(format!("{base}/auth/login_flow"))
            .json(&json!({"client_id": client_id, "handler": ["homeassistant", null], "redirect_uri": format!("{base}/?auth_callback=1")}))
            .send()
            .await?
            .json()
            .await?;
        let flow_id = start["flow_id"].as_str().ok_or_else(|| anyhow!("no sign-in flow"))?.to_string();
        let step: Value = self
            .http
            .post(format!("{base}/auth/login_flow/{flow_id}"))
            .json(&json!({"client_id": client_id, "username": username, "password": password}))
            .send()
            .await?
            .json()
            .await?;
        Ok(match step["type"].as_str() {
            Some("create_entry") => PasswordCheck::Ok,
            Some("form") if step["step_id"] == "mfa" => PasswordCheck::NeedsCode { flow_id },
            _ => PasswordCheck::Wrong,
        })
    }

    pub async fn check_code(&self, flow_id: &str, code: &str) -> Result<bool> {
        let base = self.auth_base();
        let step: Value = self
            .http
            .post(format!("{base}/auth/login_flow/{flow_id}"))
            .json(&json!({"client_id": format!("{base}/"), "code": code}))
            .send()
            .await?
            .json()
            .await?;
        Ok(step["type"] == "create_entry")
    }

    // ---- standalone sign-in (OAuth with Home Assistant) ----

    /// The Home Assistant sign-in page, at an address the browser can open. RFM_HA_BROWSER_URL wins. When
    /// Home Assistant was reached by a name only containers know (homeassistant, host.docker.internal…),
    /// the browser uses the same server as this app, on Home Assistant's port.
    pub fn browser_base(&self, public: &str) -> String {
        if let Ok(u) = std::env::var("RFM_HA_BROWSER_URL") {
            if !u.trim().is_empty() {
                return u.trim().trim_end_matches('/').to_string();
            }
        }
        let host_of = |u: &str| u.split("://").nth(1).unwrap_or("").split('/').next().unwrap_or("").to_string();
        let ha_host = host_of(&self.base);
        let name = ha_host.rsplit_once(':').map(|(h, _)| h.to_string()).unwrap_or(ha_host.clone());
        let internal = matches!(name.as_str(), "homeassistant" | "home-assistant" | "hass" | "host.docker.internal" | "172.17.0.1" | "localhost" | "127.0.0.1")
            || (!name.contains('.') && !name.contains(':') && name.parse::<std::net::Ipv4Addr>().is_err());
        if !internal {
            return self.base.clone();
        }
        let port = ha_host.rsplit_once(':').map(|(_, p)| p.to_string()).unwrap_or_else(|| "8123".into());
        let pub_host = host_of(public);
        let pub_name = if pub_host.starts_with('[') { pub_host.split(']').next().map(|x| format!("{x}]")).unwrap_or(pub_host.clone()) } else { pub_host.rsplit_once(':').map(|(h, _)| h.to_string()).unwrap_or(pub_host.clone()) };
        let scheme = if public.starts_with("https") && port == "443" { "https" } else { "http" };
        format!("{scheme}://{pub_name}:{port}")
    }

    pub fn authorize_url(&self, public: &str, state: &str) -> String {
        format!(
            "{}/auth/authorize?client_id={}&redirect_uri={}&state={}&response_type=code",
            self.browser_base(public),
            urlencoding::encode(&format!("{public}/")),
            urlencoding::encode(&format!("{public}/auth/callback")),
            urlencoding::encode(state)
        )
    }

    pub async fn exchange_code(&self, public: &str, code: &str) -> Result<(String, String, u64)> {
        let v: Value = self
            .http
            .post(format!("{}/auth/token", self.base))
            .form(&[("grant_type", "authorization_code"), ("code", code), ("client_id", &format!("{public}/"))])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok((
            v["access_token"].as_str().unwrap_or_default().to_string(),
            v["refresh_token"].as_str().unwrap_or_default().to_string(),
            v["expires_in"].as_u64().unwrap_or(1800),
        ))
    }

    pub async fn refresh(&self, public: &str, refresh: &str) -> Result<(String, u64)> {
        let v: Value = self
            .http
            .post(format!("{}/auth/token", self.base))
            .form(&[("grant_type", "refresh_token"), ("refresh_token", refresh), ("client_id", &format!("{public}/"))])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok((v["access_token"].as_str().unwrap_or_default().to_string(), v["expires_in"].as_u64().unwrap_or(1800)))
    }
}
