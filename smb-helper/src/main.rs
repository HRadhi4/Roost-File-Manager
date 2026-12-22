//! rfm-smb: Roost File Manager's small helper for Windows shares and NAS drives (SMB 2 and 3).
//! It runs as its own program, one per connection, and talks to the App by lines of JSON on stdin/stdout:
//!   → {"op":"connect","host":"nas.local","port":445,"share":"Photos","user":"me","pass":"…"}
//!   → {"op":"list","path":"2024/Trip"}         ← {"ok":true,"entries":[{"name","dir","size","modified"}]}
//!   → {"op":"get","path":"a.jpg","dst":"/x"}   ← {"progress":n}… then {"ok":true}
//!   → {"op":"put","src":"/x","path":"a.jpg"}   ← {"progress":n}… then {"ok":true}
//!   → {"op":"mkdir"|"remove"|"rename", …}      ← {"ok":true} or {"err":"…"}
//! Paths inside the share use "/" and never start with "/"; nothing outside the share can be named.
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{json, Value};
use smb::{Client, ClientConfig, ConnectionConfig, Directory, FileAccessMask, FileCreateArgs, UncPath};
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

#[derive(Deserialize)]
struct Req {
    op: String,
    #[serde(default)]
    host: String,
    #[serde(default)]
    port: u16,
    #[serde(default)]
    share: String,
    #[serde(default)]
    user: String,
    #[serde(default)]
    pass: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    to: String,
    #[serde(default)]
    src: String,
    #[serde(default)]
    dst: String,
    #[serde(default)]
    dir: bool,
}

const BLOCK: usize = 1 << 20;

fn say(v: Value) {
    println!("{v}");
}

/// A path inside the share, made safe: plain names only, joined with "\".
fn inside(p: &str) -> Result<String, String> {
    let mut parts = Vec::new();
    for part in p.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => return Err("That path isn't allowed.".into()),
            s if s.contains(':') || s.chars().any(|c| c.is_control()) => return Err("That name isn't allowed.".into()),
            s => parts.push(s),
        }
    }
    Ok(parts.join("\\"))
}

/// SMB errors in words people know.
fn plain(e: smb::Error) -> String {
    let s = format!("{e:?}");
    let low = s.to_lowercase();
    // A wrong password on a NAS that turns unknown sign-ins into guests ends in an unsigned guest session.
    if low.contains("logonfailure") || low.contains("signing is required") || low.contains("before sspi authentication") || low.contains("c000006d") || low.contains("3221225581") { "The user name or password isn't right.".into() }
    else if low.contains("badnetworkname") || low.contains("c00000cc") || low.contains("3221225676") { "That shared folder isn't on this computer. Check its name.".into() }
    else if low.contains("accessdenied") || low.contains("c0000022") || low.contains("3221225506") { "This account isn't allowed to do that here.".into() }
    else if low.contains("objectnamenotfound") || low.contains("objectpathnotfound") || low.contains("c0000034") || low.contains("c000003a") { "That file or folder isn't there any more.".into() }
    else if low.contains("objectnamecollision") || low.contains("c0000035") { "Something with that name is already there.".into() }
    else if low.contains("directorynotempty") || low.contains("c0000101") { "That folder isn't empty.".into() }
    else if low.contains("timeout") || low.contains("connection refused") || low.contains("unreachable") || low.contains("could not resolve") { "Can't reach that computer. Check its name or address and that it is on.".into() }
    else { format!("The other computer said no: {}", s.chars().take(200).collect::<String>()) }
}

struct Conn {
    client: Client,
    root: UncPath,
}

impl Conn {
    fn at(&self, p: &str) -> Result<UncPath, String> {
        let rel = inside(p)?;
        Ok(if rel.is_empty() { self.root.clone() } else { self.root.clone().with_path(&rel) })
    }

    async fn list(&self, p: &str) -> Result<Value, String> {
        let dir = self.client.create_file(&self.at(p)?, &FileCreateArgs::make_open_existing(FileAccessMask::new().with_generic_read(true)).with_options(smb::CreateOptions::new().with_directory_file(true))).await.map_err(plain)?;
        let dir = Arc::new(dir.unwrap_dir());
        let mut out = Vec::new();
        {
            let mut it = Directory::query::<smb::FileDirectoryInformation>(&dir, "*").await.map_err(plain)?;
            while let Some(e) = it.next().await {
                let e = e.map_err(plain)?;
                let name = e.file_name.to_string();
                if name == "." || name == ".." {
                    continue;
                }
                let modified = (e.last_write_time.date_time().assume_utc().unix_timestamp()).max(0);
                out.push(json!({"name": name, "dir": e.file_attributes.directory(), "size": e.end_of_file, "modified": modified}));
                if out.len() >= 50_000 {
                    break;
                }
            }
        }
        let _ = dir.close().await;
        Ok(json!({"entries": out}))
    }

    async fn get(&self, p: &str, dst: &str) -> Result<Value, String> {
        let f = self.client.create_file(&self.at(p)?, &FileCreateArgs::make_open_existing(FileAccessMask::new().with_generic_read(true))).await.map_err(plain)?;
        let f = f.unwrap_file();
        let mut out = tokio::fs::File::create(dst).await.map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; BLOCK];
        let mut pos = 0u64;
        let res = async {
            loop {
                let n = f.read_block(&mut buf, pos, None, false).await.map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n]).await.map_err(|e| e.to_string())?;
                pos += n as u64;
                say(json!({"progress": n}));
            }
            out.flush().await.map_err(|e| e.to_string())
        }
        .await;
        let _ = f.close().await;
        res.map(|_| json!({"size": pos}))
    }

    async fn put(&self, src: &str, p: &str) -> Result<Value, String> {
        let mut input = tokio::fs::File::open(src).await.map_err(|e| e.to_string())?;
        let f = self.client.create_file(&self.at(p)?, &FileCreateArgs::make_overwrite(Default::default(), Default::default())).await.map_err(plain)?;
        let f = f.unwrap_file();
        let mut buf = vec![0u8; BLOCK];
        let mut pos = 0u64;
        let res = async {
            loop {
                let n = input.read(&mut buf).await.map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                let mut done = 0;
                while done < n {
                    done += f.write_block(&buf[done..n], pos + done as u64, None).await.map_err(|e| e.to_string())?;
                }
                pos += n as u64;
                say(json!({"progress": n}));
            }
            Ok::<(), String>(())
        }
        .await;
        let _ = f.close().await;
        res.map(|_| json!({"size": pos}))
    }

    async fn mkdir(&self, p: &str) -> Result<Value, String> {
        let d = self.client.create_file(&self.at(p)?, &FileCreateArgs::make_create_new(smb::FileAttributes::new().with_directory(true), smb::CreateOptions::new().with_directory_file(true))).await.map_err(plain)?;
        close(&d).await;
        Ok(json!({}))
    }

    async fn remove(&self, p: &str, dir: bool) -> Result<Value, String> {
        if inside(p)?.is_empty() {
            return Err("The shared folder itself can't be deleted from here.".into());
        }
        let opts = if dir { smb::CreateOptions::new().with_directory_file(true) } else { smb::CreateOptions::new().with_non_directory_file(true) };
        let r = self.client.create_file(&self.at(p)?, &FileCreateArgs::make_open_existing(FileAccessMask::new().with_delete(true).with_generic_read(true)).with_options(opts)).await.map_err(plain)?;
        let res = match &r {
            smb::Resource::File(f) => f.set_info(smb::FileDispositionInformation::default()).await,
            smb::Resource::Directory(d) => d.set_info(smb::FileDispositionInformation::default()).await,
            _ => Ok(()),
        };
        close(&r).await;
        res.map_err(plain).map(|_| json!({}))
    }

    async fn rename(&self, from: &str, to: &str) -> Result<Value, String> {
        let target = inside(to)?;
        if target.is_empty() || inside(from)?.is_empty() {
            return Err("That name isn't allowed.".into());
        }
        let r = self.client.create_file(&self.at(from)?, &FileCreateArgs::make_open_existing(FileAccessMask::new().with_delete(true).with_generic_read(true))).await.map_err(plain)?;
        let info = smb::FileRenameInformation { replace_if_exists: false.into(), root_directory: 0, file_name: target.as_str().into() };
        let res = match &r {
            smb::Resource::File(f) => f.set_info(info).await,
            smb::Resource::Directory(d) => d.set_info(info).await,
            _ => Ok(()),
        };
        close(&r).await;
        res.map_err(plain).map(|_| json!({}))
    }
}

async fn close(r: &smb::Resource) {
    let _ = match r {
        smb::Resource::File(f) => f.close().await,
        smb::Resource::Directory(d) => d.close().await,
        _ => Ok(()),
    };
}

async fn connect(r: &Req) -> Result<Conn, String> {
    let host = r.host.trim().trim_start_matches("\\\\").trim_start_matches("smb://");
    if host.is_empty() || host.contains(['\\', '/', ' ']) {
        return Err("Type the computer's name or address only, like nas.local or 192.168.1.20.".into());
    }
    let share = r.share.trim().trim_matches(['/', '\\']);
    if share.is_empty() || share.contains(['\\', '/']) {
        return Err("Type the shared folder's name, like Photos.".into());
    }
    let root = UncPath::from_str(&format!("\\\\{host}\\{share}")).map_err(|_| "That address isn't valid.".to_string())?;
    // Guest sign-in isn't supported (Windows itself has blocked it by default for years): an account is needed.
    if r.user.trim().is_empty() {
        return Err("Type the user name and password for this shared folder.".into());
    }
    let user = r.user.trim();
    // Most computers answer the usual opening; a few small NAS boxes only understand the SMB2-only one.
    let mut last = String::new();
    for smb2_only in [false, true] {
        let client = Client::new(ClientConfig {
            connection: ConnectionConfig {
                port: if r.port == 0 || r.port == 445 { None } else { Some(r.port) },
                timeout: Some(Duration::from_secs(15)),
                allow_unsigned_guest_access: false,
                smb2_only_negotiate: smb2_only,
                ..Default::default()
            },
            ..Default::default()
        });
        match client.share_connect(&root, user, r.pass.clone()).await {
            Ok(()) => return Ok(Conn { client, root }),
            Err(e) => {
                let invalid = matches!(e, smb::Error::InvalidMessage(_));
                last = plain(e);
                if !invalid {
                    break;
                }
            }
        }
    }
    Err(last)
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut conn: Option<Conn> = None;
    while let Ok(Some(line)) = lines.next_line().await {
        let r: Req = match serde_json::from_str(&line) {
            Ok(r) => r,
            Err(_) => {
                say(json!({"err": "bad request"}));
                continue;
            }
        };
        let res = match (r.op.as_str(), &conn) {
            ("connect", _) => match connect(&r).await {
                Ok(c) => {
                    conn = Some(c);
                    Ok(json!({}))
                }
                Err(e) => Err(e),
            },
            ("close", _) => break,
            (_, None) => Err("Not connected.".into()),
            ("list", Some(c)) => c.list(&r.path).await,
            ("get", Some(c)) => c.get(&r.path, &r.dst).await,
            ("put", Some(c)) => c.put(&r.src, &r.path).await,
            ("mkdir", Some(c)) => c.mkdir(&r.path).await,
            ("remove", Some(c)) => c.remove(&r.path, r.dir).await,
            ("rename", Some(c)) => c.rename(&r.path, &r.to).await,
            _ => Err("Unknown request.".into()),
        };
        match res {
            Ok(mut v) => {
                v["ok"] = json!(true);
                say(v);
            }
            Err(e) => say(json!({"err": e})),
        }
    }
    if let Some(c) = conn {
        let _ = c.client.close().await;
    }
}
