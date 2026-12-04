use super::Result;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone, Deserialize, Serialize)]
pub struct VerifiedEntry {
    pub program: PathBuf,
    pub script: Option<PathBuf>,
    pub desktop: bool,
    #[serde(default)]
    pub args: Vec<String>,
    pub hashes: Vec<String>,
    pub model: String,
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
        for (path, digest) in paths.zip(&self.hashes) {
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

    pub async fn check_connection(
        &self,
        binary: &Path,
        context: &serde_json::Value,
        key_hash: &str,
    ) -> Result<()> {
        use tokio::io::AsyncWriteExt;
        let mut command = tokio::process::Command::new(binary);
        command
            .env("BUN_BE_BUN", "1")
            .env_remove("NODE_OPTIONS")
            .env_remove("BUN_OPTIONS")
            .arg(
                binary
                    .parent()
                    .ok_or("launch")?
                    .with_file_name("setup")
                    .join("validate-launch.mjs"),
            )
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(0x08000000);
        let mut child = command.spawn().map_err(|_| "launch")?;
        child
            .stdin
            .take()
            .ok_or("launch")?
            .write_all(
                &serde_json::to_vec(
                    &serde_json::json!({"context":context, "verified":self,"keyHash":key_hash}),
                )
                .map_err(|_| "launch")?,
            )
            .await
            .map_err(|_| "launch")?;
        if child.wait().await.map_err(|_| "launch")?.success() {
            Ok(())
        } else {
            Err("configConflict")
        }
    }

    pub fn open(
        &self,
        directory: Option<&Path>,
        _workspace: &Path,
        agy_root: Option<&Path>,
    ) -> Result<()> {
        self.validate()?;
        let cwd = directory
            .map(Path::to_owned)
            .or_else(|| {
                std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                    .map(PathBuf::from)
            })
            .ok_or("launch")?;
        if !cwd.is_absolute() || !cwd.is_dir() {
            return Err("launch");
        }
        let mut args: Vec<OsString> = self
            .script
            .iter()
            .map(|p| p.as_os_str().to_owned())
            .collect();
        args.extend(self.args.iter().map(OsString::from));
        let program = self.program.as_path();
        #[cfg(unix)]
        let mut program = program;
        if let Some(_root) = agy_root {
            args.extend([
                "--model".into(),
                format!("gemini-api://{}", self.model).into(),
            ]);
            #[cfg(unix)]
            {
                // 桌面终端可能已经运行；从同一份受管环境读取本次连接。
                let mut invocation: Vec<OsString> = vec![
                    "-c".into(),
                    r#"{ IFS= read -r GOOGLE_GEMINI_BASE_URL && IFS= read -r GEMINI_API_KEY; } < "$1" || exit 1
export GOOGLE_GEMINI_BASE_URL GEMINI_API_KEY
shift
exec "$@""#.into(),
                    "agy".into(), _root.join("antigravity-environment").into_os_string(),
                    program.as_os_str().to_owned(),
                ];
                invocation.append(&mut args);
                args = invocation;
                program = Path::new("/bin/sh");
            }
        }
        let mut cmd = Command::new(program);
        #[cfg(windows)]
        if agy_root.is_some() {
            let registry = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
                .open_subkey("Environment")
                .map_err(|_| "storage")?;
            for name in ["GOOGLE_GEMINI_BASE_URL", "GEMINI_API_KEY"] {
                let value: String = registry.get_value(name).map_err(|_| "storage")?;
                cmd.env(name, value);
            }
        }
        cmd.args(&args).current_dir(&cwd);
        if !self.desktop {
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x00000010);
            }
            #[cfg(target_os = "linux")]
            {
                cmd = Command::new("x-terminal-emulator");
                cmd.current_dir(&cwd).arg("-e").arg(program).args(&args);
            }
            #[cfg(target_os = "macos")]
            {
                use std::{io::Write, os::unix::fs::PermissionsExt};
                fn quote(p: &Path) -> Result<String> {
                    Ok(format!(
                        "'{}'",
                        p.to_str().ok_or("launch")?.replace('\'', "'\\''")
                    ))
                }
                let mut file = tempfile::Builder::new()
                    .suffix(".command")
                    .tempfile_in(_workspace)
                    .map_err(|_| "launch")?;
                let args = args
                    .iter()
                    .map(|arg| quote(Path::new(arg)))
                    .collect::<Result<Vec<_>>>()?
                    .join(" ");
                writeln!(
                    file,
                    "#!/bin/sh\nset -eu\n/bin/rm -f -- \"$0\"\ncd {}\nexec {} {}",
                    quote(&cwd)?,
                    quote(program)?,
                    args
                )
                .map_err(|_| "launch")?;
                std::fs::set_permissions(file.path(), std::fs::Permissions::from_mode(0o700))
                    .map_err(|_| "launch")?;
                let (_, path) = file.keep().map_err(|_| "launch")?;
                cmd = Command::new("/usr/bin/open");
                cmd.args(["-a", "Terminal"]).arg(path);
            }
        }
        cmd.spawn().map(|_| ()).map_err(|_| "launch")
    }
}

pub async fn clean_connection(
    binary: &Path,
    root: &Path,
    platform: &str,
    restore: bool,
) -> Result<()> {
    if !restore {
        let (binding, recovery) = match platform {
            "codex" => ("connection-codex.saved", "connection-codex.pending"),
            "claude" => ("connection-claude.saved", "connection-claude.pending"),
            "gemini" => ("gemini-pi-binding.json", "gemini-native-binding"),
            "antigravity" => (
                "antigravity-gateway-binding.json",
                "connection-antigravity.pending",
            ),
            _ => return Err("storage"),
        };
        if !root.join(binding).try_exists().map_err(|_| "storage")?
            && !root.join(recovery).try_exists().map_err(|_| "storage")?
        {
            return Ok(());
        }
    }
    let mut command = tokio::process::Command::new(binary);
    command
        .env("BUN_BE_BUN", "1")
        .env_remove("BUN_OPTIONS")
        .env_remove("NODE_OPTIONS")
        .arg(
            binary
                .parent()
                .ok_or("storage")?
                .with_file_name("setup")
                .join("remove-key.mjs"),
        )
        .arg(root)
        .arg(platform)
        .arg(if restore { "restore" } else { "remove" })
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    let status = tokio::time::timeout(std::time::Duration::from_secs(60), command.status())
        .await
        .map_err(|_| "storage")?
        .map_err(|_| "storage")?;
    if status.success() {
        Ok(())
    } else if status.code() == Some(2) {
        Err("restoreConflict")
    } else {
        Err("storage")
    }
}
