//! Small JSON files kept in the app's private data folder, written safely.
use serde::{de::DeserializeOwned, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

pub struct Store<T> {
    path: PathBuf,
    value: RwLock<T>,
}

impl<T: Serialize + DeserializeOwned + Default + Clone> Store<T> {
    pub fn open(path: PathBuf) -> Self {
        let value = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Store { path, value: RwLock::new(value) }
    }

    pub fn get(&self) -> T {
        self.value.read().unwrap().clone()
    }

    pub fn read<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        f(&self.value.read().unwrap())
    }

    /// Change and save in one step.
    pub fn update<R>(&self, f: impl FnOnce(&mut T) -> R) -> std::io::Result<R> {
        let mut guard = self.value.write().unwrap();
        let r = f(&mut guard);
        write_private(&self.path, &serde_json::to_vec_pretty(&*guard).unwrap_or_default())?;
        Ok(r)
    }
}

/// Write a file only the app can read, replacing it in one step so it is never half written.
pub fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    {
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}
