use super::{Result, ToolId, catalog};
use async_trait::async_trait;
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::io::AsyncReadExt;

#[derive(Clone, Debug)]
pub struct Candidate {
    pub path: PathBuf,
    pub runner: PathBuf,
    pub prefix: Vec<String>,
    pub source: &'static str,
}
impl Candidate {
    pub fn native(path: PathBuf, source: &'static str) -> Self {
        Self {
            runner: path.clone(),
            path,
            prefix: vec![],
            source,
        }
    }
}

#[async_trait]
pub trait Host: Send + Sync {
    fn candidates(&self, tool: ToolId) -> Result<Vec<Candidate>>;
    async fn version(&self, tool: ToolId, candidate: &Candidate) -> Result<String>;
    fn terminal_ready(&self, _binary: &Path) -> Result<bool> {
        Ok(true)
    }
    fn register_terminal(&self, _binary: &Path) -> Result<()> {
        Ok(())
    }
}

pub struct SystemHost;

fn add_directory(
    result: &mut Vec<Candidate>,
    tool: ToolId,
    dir: &Path,
    windows: bool,
    node: Option<&Path>,
) -> Result<()> {
    let before = result.len();
    let path = dir.join(tool.binary(windows));
    match std::fs::metadata(&path) {
        Ok(meta) if meta.is_file() && !result.iter().any(|c| c.path == path) => {
            result.push(Candidate::native(path, "existing"))
        }
        Err(error)
            if !matches!(
                error.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            ) =>
        {
            return Err("无法读取工具路径，请检查目录权限".into());
        }
        _ => (),
    }
    // npm 的包装脚本不通过 shell 执行；解析已知包入口，固定传入 --version。
    if windows {
        let package = match tool {
            ToolId::Claude => "@anthropic-ai/claude-code",
            ToolId::Codex => "@openai/codex",
        };
        let base = dir.join("node_modules").join(package);
        let native = base.join("bin").join(tool.binary(true));
        if native.is_file() && !result.iter().any(|c| c.path == native) {
            result.push(Candidate::native(native, "existing"));
        }
        let js = base.join(match tool {
            ToolId::Claude => "cli.js",
            ToolId::Codex => "bin/codex.js",
        });
        let local_node = dir.join("node.exe");
        let node = if local_node.is_file() {
            Some(local_node.as_path())
        } else {
            node
        };
        if let Some(node) = node.filter(|_| js.is_file()) {
            if !result.iter().any(|c| c.path == js) {
                result.push(Candidate {
                    runner: node.to_path_buf(),
                    prefix: vec![js.to_string_lossy().into_owned()],
                    path: js,
                    source: "existing",
                });
            }
        }
        if result.len() == before
            && !result.iter().any(|c| c.path.starts_with(dir))
            && ["cmd", "ps1"]
                .iter()
                .any(|ext| dir.join(format!("{}.{ext}", tool.id())).is_file())
        {
            // 保留不可解析候选供检测器报告错误；其他目录仍可能有可复用的兼容版本。
            let wrapper = ["cmd", "ps1"]
                .iter()
                .map(|ext| dir.join(format!("{}.{ext}", tool.id())))
                .find(|p| p.is_file())
                .unwrap();
            result.push(Candidate {
                path: wrapper,
                runner: PathBuf::new(),
                prefix: vec![],
                source: "existing",
            });
        }
    }
    Ok(())
}

#[async_trait]
impl Host for SystemHost {
    fn terminal_ready(&self, binary: &Path) -> Result<bool> {
        super::terminal::ready(binary)
    }
    fn register_terminal(&self, binary: &Path) -> Result<()> {
        super::terminal::register(binary)
    }
    fn candidates(&self, tool: ToolId) -> Result<Vec<Candidate>> {
        let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
            .map(|v| {
                std::env::split_paths(&v)
                    .filter(|p| p.is_absolute())
                    .collect()
            })
            .unwrap_or_default();
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
        if let Some(home) = home {
            dirs.push(PathBuf::from(home).join(".local/bin"));
        }
        if cfg!(windows) {
            if let Some(appdata) = std::env::var_os("APPDATA") {
                dirs.push(PathBuf::from(appdata).join("npm"));
            }
        } else {
            dirs.extend([
                PathBuf::from("/usr/local/bin"),
                PathBuf::from("/opt/homebrew/bin"),
            ]);
        }
        let node = dirs
            .iter()
            .map(|d| d.join("node.exe"))
            .find(|p| p.is_file());
        let mut result = vec![];
        for dir in dirs {
            add_directory(&mut result, tool, &dir, cfg!(windows), node.as_deref())?;
        }
        Ok(result)
    }

    async fn version(&self, tool: ToolId, candidate: &Candidate) -> Result<String> {
        if candidate.runner.as_os_str().is_empty() {
            return Err(
                "检测到工具命令包装器，但无法安全解析其入口，请检查 Node 与工具安装".into(),
            );
        }
        run_version(tool, candidate, Duration::from_secs(12)).await
    }
}

pub async fn run_version(tool: ToolId, candidate: &Candidate, timeout: Duration) -> Result<String> {
    let mut command = tokio::process::Command::new(&candidate.runner);
    command
        .args(&candidate.prefix)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    command
        .env("DISABLE_AUTOUPDATER", "1")
        .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1");
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    let mut child = command
        .spawn()
        .map_err(|_| "工具无法执行，请检查文件权限或运行环境".to_string())?;
    let stdout = child.stdout.take().ok_or("无法读取工具版本")?;
    let result = tokio::time::timeout(timeout, async {
        let mut bytes = vec![];
        stdout
            .take(4097)
            .read_to_end(&mut bytes)
            .await
            .map_err(|_| "无法读取工具版本")?;
        if bytes.len() > 4096 {
            return Err("工具版本输出异常".to_string());
        }
        let status = child.wait().await.map_err(|_| "工具版本进程异常")?;
        if !status.success() {
            return Err("工具版本查询失败，请检查运行环境".into());
        }
        parse_version(tool, &String::from_utf8_lossy(&bytes))
    })
    .await;
    match result {
        Ok(value) => {
            if value.is_err() {
                let _ = child.kill().await;
            }
            value
        }
        Err(_) => {
            let _ = child.kill().await;
            Err("工具版本查询超时，请重试".into())
        }
    }
}

pub fn parse_version(tool: ToolId, text: &str) -> Result<String> {
    let identity = match tool {
        ToolId::Claude => text.to_ascii_lowercase().contains("claude"),
        ToolId::Codex => text.to_ascii_lowercase().contains("codex"),
    };
    if !identity {
        return Err("命令输出无法识别为所选工具".into());
    }
    text.split_whitespace()
        .map(|v| v.trim_start_matches('v'))
        .find(|v| catalog::version(v).is_ok())
        .map(str::to_owned)
        .ok_or("无法识别工具版本，请检查命令入口".into())
}

pub fn managed_candidates(root: &Path, tool: ToolId) -> Result<Vec<Candidate>> {
    let dir = root.join("installs").join(tool.id());
    if !dir.exists() {
        return Ok(vec![]);
    }
    super::storage::ensure_owned(root, &dir)?;
    let mut entries = vec![];
    for item in std::fs::read_dir(dir).map_err(|_| "无法读取应用管理的工具目录")? {
        let item = item.map_err(|_| "无法读取工具安装记录")?;
        let name = item.file_name().to_string_lossy().into_owned();
        if let Ok(version) = catalog::version(&name) {
            let path = item.path();
            super::storage::ensure_owned(root, &path)?;
            if path.join(".complete").is_file() {
                let binary = path.join(tool.binary(cfg!(windows)));
                super::storage::ensure_owned(root, &binary)?;
                if binary.is_file() {
                    entries.push((version, Candidate::native(binary, "managed")));
                }
            }
        }
    }
    entries.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(entries.into_iter().map(|(_, c)| c).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recognizes_identity_and_compatibility() {
        assert_eq!(
            parse_version(ToolId::Claude, "2.1.334 (Claude Code)\n").unwrap(),
            "2.1.334"
        );
        assert_eq!(
            parse_version(ToolId::Codex, "codex-cli 0.173.0").unwrap(),
            "0.173.0"
        );
        assert!(parse_version(ToolId::Claude, "python 2.1.0").is_err());
        assert!(!catalog::compatible(ToolId::Claude, "1.0.0"));
        assert!(!catalog::compatible(ToolId::Codex, "0.1.0"));
    }
    #[test]
    fn npm_native_with_spaces_is_resolved_without_shell() {
        let root = super::super::tests::Temp::new();
        let dir = root.0.join("with spaces");
        let bin = dir.join("node_modules/@anthropic-ai/claude-code/bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("claude.exe"), "fixture").unwrap();
        let mut candidates = vec![];
        add_directory(&mut candidates, ToolId::Claude, &dir, true, None).unwrap();
        assert_eq!(candidates.len(), 1);
        assert!(candidates[0].prefix.is_empty());
        assert_eq!(candidates[0].runner, bin.join("claude.exe"));
    }
    #[tokio::test]
    async fn unknown_wrapper_is_not_reported_as_missing() {
        let root = super::super::tests::Temp::new();
        std::fs::write(root.0.join("claude.cmd"), "unrecognized wrapper").unwrap();
        let mut candidates = vec![];
        add_directory(&mut candidates, ToolId::Claude, &root.0, true, None).unwrap();
        assert_eq!(candidates.len(), 1);
        assert!(
            SystemHost
                .version(ToolId::Claude, &candidates[0])
                .await
                .is_err()
        );
    }
}
