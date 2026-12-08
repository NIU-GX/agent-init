use super::{Result, catalog, launch::VerifiedEntry};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

// 只保存启动验收所需的数据。Pi 的临时工作区包含认证资料，不能直接持久化。
#[derive(Serialize, Deserialize)]
pub(super) struct Installed {
    pub family: String,
    pub key_hash: String,
    pub started_at: u64,
    pub entry: VerifiedEntry,
    pub context: Value,
}

pub(super) fn path(root: &Path, platform: &str) -> Result<PathBuf> {
    if !catalog::CLIENTS.iter().any(|c| c.id == platform) {
        return Err("unavailable");
    }
    Ok(root.join(format!("installed-{platform}.json")))
}

pub(super) fn key_hash(key: &str) -> String {
    format!("{:x}", Sha256::digest(key.as_bytes()))
}

impl Installed {
    pub fn matches_kind(&self, kind: Option<&str>) -> bool {
        kind.is_none_or(|k| self.entry.desktop == (k == "desktop"))
    }

    pub fn save(&self, root: &Path, platform: &str) -> Result<()> {
        let dest = path(root, platform)?;
        let mut file = tempfile::NamedTempFile::new_in(root).map_err(|_| "recordStorage")?;
        serde_json::to_writer(&mut file, self).map_err(|_| "recordStorage")?;
        file.as_file().sync_all().map_err(|_| "recordStorage")?;
        file.persist(dest).map_err(|_| "recordStorage")?;
        Ok(())
    }

    pub fn load(root: &Path, platform: &str) -> Result<Option<Self>> {
        match fs::File::open(path(root, platform)?) {
            Ok(file) => serde_json::from_reader(file)
                .map(Some)
                .map_err(|_| "recordStorage"),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(_) => Err("recordStorage"),
        }
    }

    pub fn snapshot(&self, platform: &str) -> Value {
        json!({"id": format!("installed:{platform}"), "startedAt":self.started_at,
            "status":"ready", "phase":"verify", "installed":true, "canRetry":false,
            "message":"已读取上次验证通过的客户端，可以直接打开。"})
    }
}

pub(super) fn forget(root: &Path, platform: &str) -> Result<()> {
    match fs::remove_file(path(root, platform)?) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(_) => Err("recordStorage"),
    }
}
