use super::{Result, catalog, task::Job};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    process::Stdio,
};

const EXT: &str = if cfg!(windows) { "ps1" } else { "sh" };

#[derive(Serialize, Deserialize)]
struct Snapshot {
    instructions: String,
    instructions_hash: String,
    context: Value,
    // None 表示从旧安装迁移，仅可在线管理。
    job: Option<String>,
    offline_hash: Option<String>,
}

#[derive(Default, Serialize, Deserialize)]
struct State {
    committed: Option<Snapshot>,
    pending: Option<Snapshot>,
    // 即使中断后再次 pin，保留最后一次在修改配置前封存的恢复命令。
    recovery_hash: Option<String>,
}

fn path(root: &Path, platform: &str) -> Result<PathBuf> {
    if !catalog::CLIENTS.iter().any(|c| c.id == platform) {
        return Err("unavailable");
    }
    Ok(root.join(format!("skill-state-{platform}.json")))
}

fn script(root: &Path, platform: &str) -> PathBuf {
    root.join(format!("skill-offline-{platform}.{EXT}"))
}

fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn remove(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(_) => Err("recordStorage"),
    }
}

fn persist(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(path.parent().ok_or("recordStorage")?)
        .map_err(|_| "recordStorage")?;
    file.write_all(bytes).map_err(|_| "recordStorage")?;
    file.as_file().sync_all().map_err(|_| "recordStorage")?;
    file.persist(path).map_err(|_| "recordStorage")?;
    Ok(())
}

impl State {
    fn save(&self, root: &Path, platform: &str) -> Result<()> {
        persist(
            &path(root, platform)?,
            &serde_json::to_vec(self).map_err(|_| "recordStorage")?,
        )
    }

    fn read(root: &Path, platform: &str) -> Result<Self> {
        let file = match fs::File::open(path(root, platform)?) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(_) => return Err("recordStorage"),
        };
        let state: Self = serde_json::from_reader(file).map_err(|_| "recordStorage")?;
        for snap in state.pending.iter().chain(&state.committed) {
            if snap.context["platform"] != platform
                || snap.instructions_hash != digest(snap.instructions.as_bytes())
            {
                return Err("recoveryIntegrity");
            }
        }
        Ok(state)
    }
}

pub(super) fn exists(root: &Path, platform: &str) -> Result<bool> {
    path(root, platform)?
        .try_exists()
        .map_err(|_| "recordStorage")
}

pub(super) fn load(root: &Path, platform: &str) -> Result<(String, Value)> {
    let state = State::read(root, platform)?;
    let snapshot = state
        .pending
        .or(state.committed)
        .ok_or("skillStateMissing")?;
    Ok((snapshot.instructions, snapshot.context))
}

pub(super) fn pin(job: &Job, input: &Value) -> Result<()> {
    let provider = &input["piProvider"];
    let api = provider["api"].as_str().ok_or("piProtocol")?;
    let base = provider["baseUrl"].as_str().ok_or("piGateway")?;
    let mut context = json!({"platform":job.platform,"root":job.root,"target":job.target,"candidates":job.candidates,"piModel":job.model,"piProtocol":api,"piProvider":{"baseUrl":base,"api":api,"model":job.model}});
    for field in [
        "operation",
        "directory",
        "os",
        "arch",
        "fileCredential",
        "installedRecord",
        "workspace",
    ] {
        if let Some(value) = input.get(field) {
            context[field] = value.clone();
        }
    }
    if let Some(binding) = input.get("binding") {
        context["binding"] = json!({"baseUrl":binding["baseUrl"], "protocol":binding["protocol"], "model":binding["model"]});
    }
    let mut state = State::read(&job.root, &job.platform)?;
    state.pending = Some(Snapshot {
        instructions: job.instructions.clone(),
        instructions_hash: digest(job.instructions.as_bytes()),
        context,
        job: Some(job.id.clone()),
        offline_hash: None,
    });
    state.save(&job.root, &job.platform)?;
    // 固定路径仅作本轮输出。所有已经封存的版本都有独立的摘要寻址文件。
    remove(&script(&job.root, &job.platform))
}

pub(super) fn migrate(
    root: &Path,
    platform: &str,
    instructions: &str,
    context: Value,
) -> Result<()> {
    let committed = Snapshot {
        instructions: instructions.into(),
        instructions_hash: digest(instructions.as_bytes()),
        context,
        job: None,
        offline_hash: None,
    };
    State {
        committed: Some(committed),
        ..Default::default()
    }
    .save(root, platform)
}

fn script_bytes(path: &Path) -> Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path).map_err(|_| "restoreConflict")?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > 1024 * 1024 {
        return Err("restoreConflict");
    }
    fs::read(path).map_err(|_| "recordStorage")
}

fn archived(root: &Path, platform: &str, hash: &str) -> Result<PathBuf> {
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("recoveryIntegrity");
    }
    Ok(root.join(format!("skill-sealed-{platform}-{hash}.{EXT}")))
}

fn verified(root: &Path, platform: &str, hash: &str) -> Result<Vec<u8>> {
    let bytes = script_bytes(&archived(root, platform, hash)?)?;
    if digest(&bytes) != hash {
        return Err("recoveryIntegrity");
    }
    Ok(bytes)
}

pub(super) fn checkpoint_if_present(job: &Job) -> Result<()> {
    match fs::symlink_metadata(script(&job.root, &job.platform)) {
        Ok(_) => checkpoint(job),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(_) => Err("recordStorage"),
    }
}

// RPC 事件通过管道传送，宿主可能在下一次写入之后才消费上一次完成事件。
// 对直接发布到恢复入口的 write，以成功工具调用的内容核对磁盘检查点。
pub(super) fn script_write(job: &Job, args: &Value) -> Option<String> {
    let path = Path::new(args["path"].as_str()?);
    if path != script(&job.root, &job.platform) {
        return None;
    }
    Some(args["content"].as_str()?.to_owned())
}

// Pi 在脚本发布后、首次修改配置前调用。重复回执必须对应相同字节。
pub(super) fn checkpoint(job: &Job) -> Result<()> {
    let mut state = State::read(&job.root, &job.platform)?;
    let pending = state
        .pending
        .as_mut()
        .filter(|s| s.job.as_deref() == Some(&job.id))
        .ok_or("restoreConflict")?;
    let bytes = script_bytes(&script(&job.root, &job.platform))?;
    let hash = digest(&bytes);
    if let Some(expected) = &pending.offline_hash {
        if expected != &hash {
            verified(&job.root, &job.platform, expected)?;
            return Err("recoveryScriptChanged");
        }
        return Ok(());
    }
    let dest = archived(&job.root, &job.platform, &hash)?;
    if dest.try_exists().map_err(|_| "recordStorage")? {
        verified(&job.root, &job.platform, &hash)?;
    } else {
        persist(&dest, &bytes)?;
    }
    pending.offline_hash = Some(hash.clone());
    state.recovery_hash = Some(hash);
    state.save(&job.root, &job.platform)
}

pub(super) fn seal(job: &Job) -> Result<()> {
    let mut state = State::read(&job.root, &job.platform)?;
    let pending = state
        .pending
        .take()
        .filter(|s| s.job.as_deref() == Some(&job.id))
        .ok_or("restoreConflict")?;
    let hash = pending
        .offline_hash
        .as_deref()
        .ok_or("offlineRecoveryUnavailable")?;
    let bytes = verified(&job.root, &job.platform, hash)?;
    if bytes != script_bytes(&script(&job.root, &job.platform))? {
        return Err("recoveryIntegrity");
    }
    state.committed = Some(pending);
    state.save(&job.root, &job.platform)
}

// 老安装第一次在线移除密钥后，保留 Pi 为剩余还原链生成的脚本。
pub(super) fn finish_remove(root: &Path, platform: &str) -> Result<()> {
    let mut state = State::read(root, platform)?;
    if state.recovery_hash.is_some() {
        return Ok(());
    }
    let bytes = script_bytes(&script(root, platform))?;
    let hash = digest(&bytes);
    persist(&archived(root, platform, &hash)?, &bytes)?;
    state.recovery_hash = Some(hash);
    state.save(root, platform)
}

pub(super) fn check_launch(root: &Path, platform: &str) -> Result<()> {
    if State::read(root, platform)?.pending.is_some()
        || root
            .join(format!("connection-{platform}.pending"))
            .try_exists()
            .map_err(|_| "storage")?
    {
        return Err("configConflict");
    }
    Ok(())
}

pub(super) fn prepare_online(root: &Path, platform: &str) -> Result<()> {
    let state = State::read(root, platform)?;
    let output = script(root, platform);
    match state.recovery_hash {
        Some(hash) => {
            persist(&output, &verified(root, platform, &hash)?)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(output, fs::Permissions::from_mode(0o700))
                    .map_err(|_| "recordStorage")?;
            }
            Ok(())
        }
        None => remove(&output),
    }
}

pub(super) async fn replay(root: &Path, platform: &str, operation: &str) -> Result<()> {
    if !matches!(operation, "restore" | "remove" | "recover") {
        return Err("unavailable");
    }
    let hash = State::read(root, platform)?
        .recovery_hash
        .ok_or("offlineRecoveryUnavailable")?;
    let bytes = verified(root, platform, &hash)?;
    // 解释器只读取本次校验过的字节，避免校验后按原路径重新打开被替换的脚本。
    let mut copy = tempfile::Builder::new()
        .suffix(&format!(".{EXT}"))
        .tempfile_in(root)
        .map_err(|_| "recordStorage")?;
    copy.write_all(&bytes).map_err(|_| "recordStorage")?;
    let verified = copy.into_temp_path();
    #[cfg(windows)]
    let mut command = {
        let ps = PathBuf::from(std::env::var_os("SystemRoot").ok_or("storage")?)
            .join("System32/WindowsPowerShell/v1.0/powershell.exe");
        let mut cmd = tokio::process::Command::new(ps);
        cmd.creation_flags(0x08000000).args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ]);
        cmd
    };
    #[cfg(not(windows))]
    let mut command = tokio::process::Command::new("/bin/sh");
    command
        .arg(&*verified)
        .current_dir(root)
        .env("TOKEN_MATRIX_OPERATION", operation)
        .env_remove("TOKEN_MATRIX_API_KEY")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let status = tokio::time::timeout(std::time::Duration::from_secs(60), command.status())
        .await
        .map_err(|_| "restoreConflict")?
        .map_err(|_| "storage")?;
    if status.success() {
        Ok(())
    } else {
        Err("restoreConflict")
    }
}

pub(super) fn forget_recovery(root: &Path, platform: &str) -> Result<()> {
    let state = path(root, platform)?;
    remove(&script(root, platform))?;
    remove(&state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::Diagnostics;
    use std::sync::Arc;

    fn job(root: &Path, skill: &str) -> Arc<Job> {
        let target = serde_json::from_value(json!({"os":"windows","arch":"x64","product":"example","connection":{"baseUrl":"https://token-matrix.com","protocol":"messages"}})).unwrap();
        Job::new(
            "claude".into(),
            target,
            root.into(),
            tempfile::tempdir().unwrap(),
            "pi-test".into(),
            PathBuf::new(),
            skill.into(),
            vec![],
            Arc::new(Diagnostics::new(root)),
        )
    }

    fn input() -> Value {
        json!({"operation":"install", "apiKey":"private-test-value", "piProvider":{"baseUrl":"https://token-matrix.com/v1","api":"openai-responses","apiKey":"private-test-value"},"binding":{"model":"target","apiKey":"private-test-value"}})
    }

    fn write_script(job: &Job, version: &str) {
        let src = if cfg!(windows) {
            format!(
                "[IO.File]::WriteAllText((Join-Path (Get-Location) 'ran'), '{version}-' + $env:TOKEN_MATRIX_OPERATION)\n"
            )
        } else {
            format!("printf '%s' '{version}-'\"$TOKEN_MATRIX_OPERATION\" > ran\n")
        };
        fs::write(script(&job.root, &job.platform), src).unwrap();
    }

    #[tokio::test]
    async fn first_install_interrupted_before_and_after_checkpoint() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let job = job(root, "first skill");
        pin(&job, &input()).unwrap();
        checkpoint_if_present(&job).unwrap();
        assert!(checkpoint(&job).is_err());
        let (skill, ctx) = load(root, "claude").unwrap();
        assert_eq!(skill, "first skill");
        assert_eq!(
            ctx["piProvider"],
            json!({"baseUrl":"https://token-matrix.com/v1","api":"openai-responses","model":"pi-test"})
        );
        assert!(
            !fs::read_to_string(path(root, "claude").unwrap())
                .unwrap()
                .contains("private-test-value")
        );
        write_script(&job, "first");
        assert_eq!(seal(&job), Err("offlineRecoveryUnavailable"));
        assert_eq!(
            replay(root, "claude", "recover").await,
            Err("offlineRecoveryUnavailable")
        );
        assert!(!root.join("ran").exists());
        checkpoint_if_present(&job).unwrap();
        checkpoint(&job).unwrap();
        write_script(&job, "untrusted");
        assert_eq!(checkpoint(&job), Err("recoveryScriptChanged"));
        assert_eq!(seal(&job), Err("recoveryIntegrity"));
        replay(root, "claude", "restore").await.unwrap();
        assert_eq!(
            fs::read_to_string(root.join("ran")).unwrap(),
            "first-restore"
        );
        let state = State::read(root, "claude").unwrap();
        let file = archived(root, "claude", state.recovery_hash.as_deref().unwrap()).unwrap();
        fs::write(file, "changed").unwrap();
        assert_eq!(
            replay(root, "claude", "remove").await,
            Err("recoveryIntegrity")
        );
    }

    #[tokio::test]
    async fn reinstall_keeps_committed_and_interrupted_versions() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let first = job(root, "version 1");
        pin(&first, &input()).unwrap();
        write_script(&first, "first");
        checkpoint(&first).unwrap();
        seal(&first).unwrap();
        let second = job(root, "version 2");
        pin(&second, &input()).unwrap();
        replay(root, "claude", "restore").await.unwrap();
        assert_eq!(
            fs::read_to_string(root.join("ran")).unwrap(),
            "first-restore"
        );
        write_script(&second, "second");
        assert_eq!(checkpoint(&first), Err("restoreConflict"));
        checkpoint(&second).unwrap();
        pin(&second, &input()).unwrap();
        replay(root, "claude", "recover").await.unwrap();
        assert_eq!(
            fs::read_to_string(root.join("ran")).unwrap(),
            "second-recover"
        );
        let state = State::read(root, "claude").unwrap();
        let committed = state.committed.unwrap();
        assert_eq!(committed.instructions, "version 1");
        assert!(verified(root, "claude", committed.offline_hash.as_deref().unwrap()).is_ok());
        assert_eq!(check_launch(root, "claude"), Err("configConflict"));
    }
}
