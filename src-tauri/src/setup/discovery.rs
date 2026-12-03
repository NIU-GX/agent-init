use super::{Result, artifacts, catalog::Target};
use semver::Version;
use serde::Serialize;
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{io::AsyncReadExt, process::Command};

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Client {
    pub entry: PathBuf,
    pub source: &'static str,
    pub version: String,
    #[serde(skip)]
    pub program: PathBuf,
    #[serde(skip)]
    pub args: Vec<String>,
    #[serde(skip)]
    pub prefix: Option<PathBuf>,
}

impl Client {
    pub fn command(&self) -> Command {
        let mut cmd = Command::new(&self.program);
        cmd.args(&self.args);
        cmd
    }
    pub fn same_instance(&self, other: &Self) -> bool {
        self.source == other.source
            && self.prefix == other.prefix
            && (self.source == "npm" || self.entry == other.entry)
    }
}

#[derive(Clone)]
pub struct Search {
    pub dirs: Vec<PathBuf>,
    pub home: Option<PathBuf>,
    pub system: bool,
    #[cfg(test)]
    pub desktop_host: Option<std::sync::Arc<dyn super::desktop::Host>>,
    #[cfg(test)]
    pub test_node: Option<PathBuf>,
}

impl Search {
    pub fn current() -> Self {
        if cfg!(test) {
            // 所有宿主测试通过显式目录或替身接入，避免访问开发机上的真实客户端。
            return Self {
                dirs: vec![],
                home: None,
                system: false,
                #[cfg(test)]
                desktop_host: None,
                #[cfg(test)]
                test_node: None,
            };
        }
        let home =
            std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
        let mut dirs = std::env::var_os("PATH")
            .map(|p| {
                std::env::split_paths(&p)
                    .filter(|p| p.is_absolute())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if let Some(h) = &home {
            dirs.push(h.join(".local/bin"));
        }
        if cfg!(windows) {
            if let Some(p) = std::env::var_os("APPDATA") {
                dirs.push(PathBuf::from(p).join("npm"));
            }
        } else {
            dirs.extend(["/usr/local/bin".into(), "/opt/homebrew/bin".into()]);
        }
        Self {
            dirs,
            home,
            system: true,
            #[cfg(test)]
            desktop_host: None,
            #[cfg(test)]
            test_node: None,
        }
    }
    pub fn tool(&self, name: &str) -> Option<PathBuf> {
        #[cfg(test)]
        if name == "node" && self.test_node.is_some() {
            return self.test_node.clone();
        }
        self.dirs
            .iter()
            .map(|p| p.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
            .find(|p| p.is_file())
    }
}

// 区分缺失、失效的软链和无法读取，不让后两者进入首次安装分支。
pub fn exists(p: &Path) -> Result<bool> {
    match fs::symlink_metadata(p) {
        Ok(_) => Ok(true),
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            ) =>
        {
            Ok(false)
        }
        Err(_) => Err("discoveryFailed"),
    }
}

pub async fn output(cmd: Command, seconds: u64) -> Result<(bool, String)> {
    let (status, raw) = execute(cmd, seconds).await?;
    Ok((status.success(), raw))
}

pub async fn update(cmd: Command) -> Result<()> {
    let (status, _) = execute(cmd, 600).await.map_err(|e| {
        if e == "discoveryTimeout" {
            "updateTimeout"
        } else {
            "updaterBlocked"
        }
    })?;
    if status.success() {
        return Ok(());
    }
    let code = status.code().map(|c| c as u32);
    Err(match code {
        Some(5 | 740 | 0x80070005 | 0x800702e4) if cfg!(windows) => "updatePermission",
        Some(32 | 1618 | 0x80070020 | 0x80070652) if cfg!(windows) => "updateBusy",
        Some(3010 | 1641) if cfg!(windows) => "updateRestart",
        _ => "updaterBlocked",
    })
}

async fn execute(mut cmd: Command, seconds: u64) -> Result<(std::process::ExitStatus, String)> {
    let mut allowed = Vec::new();
    for k in [
        "PATH",
        "PATHEXT",
        "SystemRoot",
        "WINDIR",
        "SystemDrive",
        "COMSPEC",
        "HOME",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "TMP",
        "TEMP",
        "TMPDIR",
        "HTTPS_PROXY",
        "HTTP_PROXY",
        "NO_PROXY",
        "XDG_DATA_HOME",
        "XDG_CONFIG_HOME",
        "XDG_RUNTIME_DIR",
        "DBUS_SESSION_BUS_ADDRESS",
    ] {
        if let Some(v) = std::env::var_os(k) {
            allowed.push((k, v));
        }
    }
    cmd.env_clear()
        .envs(allowed)
        .env("LC_ALL", "C")
        .env("DISABLE_AUTOUPDATER", "1")
        .env("HOMEBREW_NO_AUTO_UPDATE", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    let mut child = cmd.spawn().map_err(|_| "discoveryFailed")?;
    let mut pipe = child
        .stdout
        .take()
        .ok_or("discoveryFailed")?
        .take(1024 * 1024 + 1);
    let mut bytes = Vec::new();
    tokio::time::timeout(Duration::from_secs(seconds), async {
        pipe.read_to_end(&mut bytes)
            .await
            .map_err(|_| "discoveryFailed")?;
        if bytes.len() > 1024 * 1024 {
            return Err("discoveryFailed");
        }
        let status = child.wait().await.map_err(|_| "discoveryFailed")?;
        Ok((
            status,
            String::from_utf8(bytes).map_err(|_| "discoveryFailed")?,
        ))
    })
    .await
    .map_err(|_| "discoveryTimeout")?
}

pub fn package(platform: &str) -> Result<&'static str> {
    match platform {
        "claude" => Ok("@anthropic-ai/claude-code"),
        "codex" => Ok("@openai/codex"),
        "gemini" => Ok("@google/gemini-cli"),
        _ => Err("unsupportedTarget"),
    }
}

fn json(path: &Path) -> Result<Value> {
    if fs::metadata(path).map_err(|_| "unknownSource")?.len() > 8 * 1024 * 1024 {
        return Err("unknownSource");
    }
    serde_json::from_slice(&fs::read(path).map_err(|_| "unknownSource")?)
        .map_err(|_| "unknownSource")
}

async fn npm_client(
    search: &Search,
    dir: &Path,
    entry: Option<&Path>,
    platform: &str,
) -> Result<Option<Client>> {
    let name = package(platform)?;
    let prefix = if cfg!(windows) {
        dir
    } else {
        let Some(prefix) = dir.parent() else {
            return Ok(None);
        };
        prefix
    };
    let modules = if cfg!(windows) {
        prefix.join("node_modules")
    } else {
        prefix.join("lib/node_modules")
    };
    let root = modules.join(name);
    let metadata = root.join("package.json");
    if !exists(&metadata)? {
        return Ok(None);
    }
    let data = json(&metadata)?;
    if data["name"] != name {
        return Err("unknownSource");
    }
    let version = data["version"].as_str().ok_or("unknownSource")?;
    Version::parse(version).map_err(|_| "unknownSource")?;
    let bin = data["bin"]
        .as_str()
        .or_else(|| data["bin"][platform].as_str())
        .ok_or("unknownSource")?
        .trim_start_matches("./");
    if !matches!(
        (platform, bin),
        ("claude", "cli.js" | "bin/claude" | "bin/claude.exe")
            | ("codex", "bin/codex.js")
            | ("gemini", "bundle/gemini.js" | "dist/index.js")
    ) {
        return Err("unknownSource");
    }
    let path = root.join(bin).canonicalize().map_err(|_| "unknownSource")?;
    if !path.starts_with(root.canonicalize().map_err(|_| "unknownSource")?) {
        return Err("unknownSource");
    }
    let package_entry = root.join(bin);
    let entry = entry.unwrap_or(&package_entry);
    if cfg!(windows)
        && entry
            .extension()
            .is_some_and(|ext| ext == "cmd" || ext == "ps1")
    {
        let shim = fs::read_to_string(entry)
            .map_err(|_| "unknownSource")?
            .replace('\\', "/");
        if !shim.contains(&format!("node_modules/{name}/{bin}")) {
            return Err("unknownSource");
        }
    } else if entry.canonicalize().map_err(|_| "unknownSource")? != path {
        return Ok(None);
    }
    // 全局安装通常没有锁文件。让管理该前缀的 npm 核对已登记的包和实际目录。
    if fs::symlink_metadata(&root)
        .map_err(|_| "unknownSource")?
        .is_symlink()
    {
        return Err("unknownSource");
    }
    let mut npm = npm_cli(search, Some(dir))?;
    npm.args(["ls", "--global", "--prefix"]).arg(prefix).args([
        "--depth=0",
        "--long",
        "--json",
        name,
    ]);
    let (ok, list) = output(npm, 20).await?;
    let tree: Value = serde_json::from_str(&list).map_err(|_| "unknownSource")?;
    let registered = &tree["dependencies"][name];
    if !ok
        || registered["version"] != version
        || registered["overridden"] == true
        || registered.get("link").and_then(|l| l.as_bool()) == Some(true)
        || registered["path"]
            .as_str()
            .and_then(|p| Path::new(p).canonicalize().ok())
            .as_ref()
            != Some(&root.canonicalize().map_err(|_| "unknownSource")?)
    {
        return Err("unknownSource");
    }
    if let Some(resolved) = registered["resolved"].as_str() {
        if !resolved.starts_with(&format!("https://registry.npmjs.org/{name}/-/")) {
            return Err("unknownSource");
        }
    }
    // Node 的模块加载器使用普通 Windows 路径，上方的规范化路径只用于校验。
    let path = root.join(bin);
    let (program, args) = if matches!(
        path.extension().and_then(|e| e.to_str()),
        Some("js" | "mjs" | "cjs")
    ) {
        let node = dir.join(format!("node{}", std::env::consts::EXE_SUFFIX));
        (
            if node.is_file() {
                node
            } else {
                search.tool("node").ok_or("runtimeMissing")?
            },
            vec![path.to_string_lossy().into_owned()],
        )
    } else {
        (path, vec![])
    };
    let client = Client {
        entry: entry.into(),
        source: "npm",
        version: version.into(),
        program,
        args,
        prefix: Some(prefix.into()),
    };
    let mut cmd = client.command();
    cmd.arg("--version");
    let (ok, text) = output(cmd, 20).await?;
    if !ok
        || !text
            .split_whitespace()
            .any(|word| word.trim_start_matches('v') == version)
    {
        return Err("clientVersionFailed");
    }
    Ok(Some(client))
}

pub async fn cli(
    search: &Search,
    platform: &str,
    target: &Target,
    legacy: &Path,
    owned_bin: &Path,
) -> Result<Option<Client>> {
    // 系统 npm 可能将全局包安装在 PATH 以外的自定义前缀。
    let mut dirs = search.dirs.clone();
    if let Some(found) = scan(search, platform, target, legacy, owned_bin, &dirs).await? {
        return Ok(Some(found));
    }
    dirs.clear();
    if search.system && search.tool("node").is_some() {
        if let Ok(mut npm) = npm_cli(search, None) {
            npm.args(["prefix", "--global"]);
            let (ok, raw) = output(npm, 15).await?;
            let prefix = PathBuf::from(raw.trim());
            if !ok || !prefix.is_absolute() {
                return Err("discoveryFailed");
            }
            let bin = if cfg!(windows) {
                prefix
            } else {
                prefix.join("bin")
            };
            if !search.dirs.contains(&bin) {
                dirs.push(bin)
            }
        }
    }
    if exists(legacy)? {
        let mut versions = vec![];
        for item in fs::read_dir(legacy).map_err(|_| "discoveryFailed")? {
            let path = item.map_err(|_| "discoveryFailed")?.path();
            if let Some(v) = path
                .file_name()
                .and_then(|s| s.to_str())
                .and_then(|s| Version::parse(s).ok())
            {
                versions.push((v, path));
            }
        }
        versions.sort_by(|a, b| b.0.cmp(&a.0));
        dirs.extend(versions.into_iter().map(|(_, p)| p));
    }
    if let Some(found) = scan(search, platform, target, legacy, owned_bin, &dirs).await? {
        return Ok(Some(found));
    }
    // 包仍存在而 npm 包装器丢失时，应用继续使用已登记的实际包入口。
    for dir in search.dirs.iter().chain(&dirs) {
        if let Some(client) = npm_client(search, dir, None, platform).await? {
            return Ok(Some(client));
        }
    }
    Ok(None)
}

async fn scan(
    search: &Search,
    platform: &str,
    target: &Target,
    legacy: &Path,
    owned_bin: &Path,
    dirs: &[PathBuf],
) -> Result<Option<Client>> {
    for dir in dirs {
        let suffixes: &[&str] = if cfg!(windows) {
            &[".ps1", ".exe", ".cmd", ".bat"]
        } else {
            &[""]
        };
        for ext in suffixes {
            let entry = dir.join(format!("{platform}{ext}"));
            if !exists(&entry)? {
                continue;
            }
            if dir == owned_bin {
                return Err(
                    if (cfg!(windows) && *ext == ".cmd") || (!cfg!(windows) && ext.is_empty()) {
                        "managedEntry"
                    } else {
                        "unknownSource"
                    },
                );
            }
            if let Some(client) = npm_client(search, dir, Some(&entry), platform).await? {
                return Ok(Some(client));
            }
            if cfg!(windows) && *ext != ".exe" {
                return Err("unknownSource");
            }
            let artifact = target.artifact.as_ref().ok_or("invalidManifest")?;
            let digest = artifacts::digest(&entry).await?;
            let exact = matches!(
                artifact.install,
                Some(super::catalog::InstallFile::CopyExecutable)
            ) && digest == artifact.sha256;
            let official = platform == "claude"
                && search
                    .home
                    .as_ref()
                    .is_some_and(|h| *dir == h.join(".local/bin"));
            let legacy_install = dir.starts_with(legacy);
            let mut version = target.version.clone();
            if !exact {
                if !official && !legacy_install {
                    return Err("unknownSource");
                }
                // 原生安装器以版本命名文件；旧应用安装以版本命名目录。
                let resolved = entry.canonicalize().map_err(|_| "discoveryFailed")?;
                // 更新后路径仍保留旧版本目录名，记录只作为查询官方摘要的版本线索。
                let receipt = dir.join(format!(".version-{digest}"));
                let hint = if legacy_install && exists(&receipt)? {
                    Some(fs::read_to_string(receipt).map_err(|_| "discoveryFailed")?)
                } else {
                    (if legacy_install {
                        dir.file_name()
                    } else {
                        resolved.file_name()
                    })
                    .and_then(|n| n.to_str())
                    .map(str::to_owned)
                };
                if let Some(v) = hint.as_deref().and_then(|s| Version::parse(s).ok()) {
                    version = v.to_string();
                    verify_claude_release(target, &version, &digest).await?;
                } else {
                    #[cfg(windows)]
                    {
                        super::desktop::signed_version(&entry, "Anthropic, PBC").await?;
                        let mut cmd = Command::new(&entry);
                        cmd.arg("--version");
                        let (ok, raw) = output(cmd, 15).await?;
                        let value = raw
                            .trim()
                            .strip_suffix(" (Claude Code)")
                            .ok_or("unknownSource")?;
                        if !ok {
                            return Err("clientVersionFailed");
                        }
                        version = Version::parse(value)
                            .map_err(|_| "clientVersionFailed")?
                            .to_string();
                    }
                    #[cfg(not(windows))]
                    return Err("unknownSource");
                }
            }
            let mut probe = Command::new(&entry);
            probe.arg("--version");
            let (ok, raw) = output(probe, 15).await?;
            if !ok
                || !raw
                    .split_whitespace()
                    .any(|s| s.trim_start_matches('v') == version)
            {
                return Err("clientVersionFailed");
            }
            return Ok(Some(Client {
                source: if legacy_install {
                    "managed"
                } else if official {
                    "native"
                } else {
                    "verifiedFile"
                },
                version,
                entry: entry.clone(),
                program: entry,
                args: vec![],
                prefix: None,
            }));
        }
    }
    Ok(None)
}

// 历史 Claude 版本使用官方平台清单核验，未核验的文件不运行版本探针。
async fn verify_claude_release(target: &Target, version: &str, digest: &str) -> Result<()> {
    if target.product != "claude-code" {
        return Err("unknownSource");
    }
    let os = match std::env::consts::OS {
        "windows" => "win32",
        "macos" => "darwin",
        "linux" => "linux",
        _ => return Err("unknownSource"),
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => return Err("unknownSource"),
    };
    let url = format!(
        "https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/{version}/manifest.json"
    );
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|_| "discoveryFailed")?;
    let mut response = client
        .get(url)
        .send()
        .await
        .map_err(|_| "discoveryFailed")?
        .error_for_status()
        .map_err(|_| "unknownSource")?;
    let mut bytes = vec![];
    while let Some(chunk) = response.chunk().await.map_err(|_| "discoveryFailed")? {
        if bytes.len() + chunk.len() > 1024 * 1024 {
            return Err("unknownSource");
        }
        bytes.extend_from_slice(&chunk);
    }
    let doc: Value = serde_json::from_slice(&bytes).map_err(|_| "unknownSource")?;
    if doc["version"] != version || doc["platforms"][format!("{os}-{arch}")]["checksum"] != digest {
        return Err("unknownSource");
    }
    Ok(())
}

pub fn native_installer(program: &Path, version: &str) -> Command {
    let mut cmd = Command::new(program);
    cmd.args(["install", version]);
    cmd
}

pub fn npm_cli(search: &Search, preferred: Option<&Path>) -> Result<Command> {
    let node = preferred
        .map(|p| p.join(format!("node{}", std::env::consts::EXE_SUFFIX)))
        .filter(|p| p.is_file())
        .or_else(|| search.tool("node"))
        .ok_or("runtimeMissing")?;
    let mut dirs: Vec<PathBuf> = preferred.map(Path::to_owned).into_iter().collect();
    dirs.push(node.parent().ok_or("runtimeMissing")?.to_owned());
    dirs.extend(search.dirs.clone());
    let cli = dirs
        .into_iter()
        .find_map(|d| {
            let local = d.join("node_modules/npm/bin/npm-cli.js");
            if local.is_file() {
                return Some(local);
            }
            let unix = d.join("npm").canonicalize().ok()?;
            unix.ends_with("npm/bin/npm-cli.js").then_some(unix)
        })
        .ok_or("updateUnavailable")?;
    let mut cmd = Command::new(node);
    cmd.arg(cli);
    Ok(cmd)
}

pub fn npm_command(
    search: &Search,
    platform: &str,
    version: &str,
    prefix: &Path,
) -> Result<Command> {
    let dir = if cfg!(windows) {
        prefix.to_owned()
    } else {
        prefix.join("bin")
    };
    let mut cmd = npm_cli(search, Some(&dir))?;
    cmd.args(["install", "--global", "--prefix"])
        .arg(prefix)
        .args([
            "--registry=https://registry.npmjs.org",
            "--no-audit",
            "--no-fund",
        ])
        .arg(format!("{}@{version}", package(platform)?));
    Ok(cmd)
}
