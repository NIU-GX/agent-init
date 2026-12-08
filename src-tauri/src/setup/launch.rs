use super::Result;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::PathBuf;

#[cfg(unix)]
#[path = "launch/unix.rs"]
mod native;
#[cfg(windows)]
#[path = "launch/windows.rs"]
mod native;

pub(super) fn open(platform: &str, entry: &VerifiedEntry, directory: Option<PathBuf>) -> Result<()> {
    let directory = directory.or_else(std::env::home_dir).ok_or("launch")?;
    if !directory.is_absolute() || !directory.is_dir() { return Err("launch"); }
    match (platform, entry.desktop) {
        ("codex", true) => entry.validate()?,
        ("claude" | "antigravity", false) => (),
        _ => return Err("launch"),
    }
    native::open(platform, entry, &directory)
}


#[derive(Clone, Deserialize, Serialize)]
pub struct VerifiedEntry {
    pub program: PathBuf,
    pub script: Option<PathBuf>,
    pub desktop: bool,
    #[serde(default)]
    pub args: Vec<String>,
    pub hashes: Vec<String>,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probe: Option<PathBuf>,
    #[serde(default, rename = "probeHash", skip_serializing_if = "Option::is_none")]
    pub probe_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bridge: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

impl VerifiedEntry {
    pub fn validate(&self) -> Result<()> {
        let paths = std::iter::once(&self.program).chain(self.script.iter());
        if self.hashes.len() != paths.clone().count() {
            return Err("launch");
        }
        let probe = self
            .probe
            .as_ref()
            .map(|path| {
                self.probe_hash
                    .as_ref()
                    .map(|hash| (path, hash))
                    .ok_or("launch")
            })
            .transpose()?;
        for (path, digest) in paths.zip(&self.hashes).chain(probe) {
            if !path.is_absolute() || !path.is_file() {
                return Err("launch");
            }
            let mut hash = Sha256::new();
            std::io::copy(
                &mut std::fs::File::open(path).map_err(|_| "launch")?,
                &mut hash,
            )
            .map_err(|_| "launch")?;
            if format!("{:x}", hash.finalize()) != *digest {
                return Err("instanceChanged");
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn verifies_probe_when_present_and_reads_old_records() {
        let root = tempfile::tempdir().unwrap();
        let program = root.path().join("program");
        let probe = root.path().join("probe");
        std::fs::write(&program, "program").unwrap();
        std::fs::write(&probe, "probe").unwrap();
        let mut entry: VerifiedEntry = serde_json::from_value(json!({"program":program,"desktop":true,"model":"m","hashes":[format!("{:x}",Sha256::digest(b"program"))]})).unwrap();
        entry.validate().unwrap();
        entry.probe = Some(probe.clone());
        assert_eq!(entry.validate(), Err("launch"));
        entry.probe_hash = Some(format!("{:x}", Sha256::digest(b"probe")));
        entry.validate().unwrap();
        std::fs::write(&probe, "changed").unwrap();
        assert_eq!(entry.validate(), Err("instanceChanged"));
    }
}
