//! Windows shares and NAS drives (SMB): spoken by a small helper program, rfm-smb, one per connection.
//! The helper is kept apart so its network library can't clash with the App's own; this side only sends
//! it plain requests and reads its answers. Passwords go to it once, over its private pipe, never as an argument.
use crate::jobs::Job;
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

pub struct Smb {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    /// The shared folder's name; every path the App gives starts with it ("/Share/…").
    share: String,
}

/// Where the helper is: next to the App's own program, or as RFM_SMB says (for tests).
fn helper() -> std::path::PathBuf {
    if let Ok(p) = std::env::var("RFM_SMB") {
        return p.into();
    }
    let next = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("rfm-smb")));
    next.filter(|p| p.exists()).unwrap_or_else(|| "/usr/local/bin/rfm-smb".into())
}

impl Smb {
    pub fn open(host: &str, port: u16, folder: &str, user: &str, password: &str) -> Result<Smb> {
        let share = folder.split('/').find(|p| !p.is_empty()).ok_or_else(|| anyhow!(crate::error::ApiError::bad("Type the shared folder's name, like Photos.")))?.to_string();
        let mut child = Command::new(helper()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|_| anyhow!("The part that opens shared folders is missing."))?;
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let mut s = Smb { child, input, output, share };
        let share = s.share.clone();
        s.call(json!({"op": "connect", "host": host, "port": port, "share": share, "user": user, "pass": password}), None)
            .map_err(|e| anyhow!(crate::error::ApiError::bad(e.to_string())))?;
        Ok(s)
    }

    /// "/Share/a/b" → "a/b" (the helper works inside the share and refuses anything else).
    fn inner(&self, path: &str) -> Result<String> {
        let p = path.trim_start_matches('/');
        let rest = p.strip_prefix(&self.share).ok_or_else(|| anyhow!("That path is outside the shared folder."))?;
        if !(rest.is_empty() || rest.starts_with('/')) {
            bail!("That path is outside the shared folder.");
        }
        Ok(rest.trim_start_matches('/').to_string())
    }

    fn call(&mut self, req: Value, job: Option<&Job>) -> Result<Value> {
        writeln!(self.input, "{req}")?;
        self.input.flush()?;
        let mut line = String::new();
        loop {
            line.clear();
            if self.output.read_line(&mut line)? == 0 {
                bail!("The shared folder stopped answering.");
            }
            let v: Value = serde_json::from_str(line.trim()).map_err(|_| anyhow!("The shared folder sent something unexpected."))?;
            if let Some(n) = v["progress"].as_u64() {
                if let Some(j) = job {
                    if let Err(e) = j.checkpoint() {
                        let _ = self.child.kill();
                        return Err(anyhow!(e));
                    }
                    j.add_done(n);
                }
                continue;
            }
            if let Some(e) = v["err"].as_str() {
                bail!("{e}");
            }
            return Ok(v);
        }
    }

    pub fn list(&mut self, path: &str) -> Result<Vec<Value>> {
        let p = self.inner(path)?;
        let v = self.call(json!({"op": "list", "path": p}), None)?;
        Ok(v["entries"].as_array().cloned().unwrap_or_default())
    }
    pub fn get(&mut self, path: &str, dst: &Path, job: &Job) -> Result<()> {
        let p = self.inner(path)?;
        self.call(json!({"op": "get", "path": p, "dst": dst}), Some(job)).map(|_| ())
    }
    pub fn put(&mut self, src: &Path, path: &str, job: &Job) -> Result<()> {
        let p = self.inner(path)?;
        self.call(json!({"op": "put", "src": src, "path": p}), Some(job)).map(|_| ())
    }
    pub fn mkdir(&mut self, path: &str) -> Result<()> {
        let p = self.inner(path)?;
        self.call(json!({"op": "mkdir", "path": p}), None).map(|_| ())
    }
    pub fn remove(&mut self, path: &str, dir: bool) -> Result<()> {
        let p = self.inner(path)?;
        self.call(json!({"op": "remove", "path": p, "dir": dir}), None).map(|_| ())
    }
    pub fn rename(&mut self, from: &str, to: &str) -> Result<()> {
        let (f, t) = (self.inner(from)?, self.inner(to)?);
        self.call(json!({"op": "rename", "path": f, "to": t}), None).map(|_| ())
    }
}

impl Drop for Smb {
    fn drop(&mut self) {
        let _ = writeln!(self.input, "{}", json!({"op": "close"}));
        let _ = self.input.flush();
        // Give it a moment to sign out politely, then make sure it is gone.
        for _ in 0..20 {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
