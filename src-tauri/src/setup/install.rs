mod lifecycle;
mod user_config;

use super::{
    Diagnostics, Result, artifacts,
    catalog::{Artifact, InstallFile, Target},
    desktop,
    discovery::{self, Client, Search},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::process::Command;

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Inspection {
    os: &'static str,
    arch: &'static str,
    pub verified_installation: Option<bool>,
    pub needs_upgrade: bool,
    pub system_installer: bool,
    pub needs_artifacts: bool,
    pub installed_client: Option<Client>,
    pub kind: String,
    pub product: String,
    pub required_version: String,
    pub compatible_minimum: String,
    pub compatible_maximum: String,
    pub terminal_visible: Option<bool>,
    pub installation_error: Option<&'static str>,
    pub user_config: Value,
    pub verified_artifacts: Vec<bool>,
    profile_file_present: bool,
}

pub struct Installation {
    pub target: Target,
    binding: std::sync::Mutex<(String, String)>,
    last_probe: std::sync::Mutex<Value>,
    pub platform: String,
    engine: &'static str,
    pub profile: PathBuf,
    pub(super) search: Search,
    selected: std::sync::Mutex<Option<Client>>,
    pending_config: std::sync::Mutex<Option<Vec<user_config::Edit>>>,
    store: PathBuf,
    cache: PathBuf,
}

impl Installation {
    pub fn new(
        target: Target,
        platform: &str,
        model: String,
        root: &Path,
        profile: PathBuf,
    ) -> Result<Self> {
        target.bounds()?;
        let engine = match (
            target.kind.as_str(),
            target.product.as_str(),
            target.adapter.as_str(),
            target.connection.protocol.as_str(),
        ) {
            ("cli", "claude-code", "claude-cli-messages", "messages") if platform == "claude" => {
                "claude"
            }
            ("cli", "codex", "codex-cli-responses", "responses") if platform == "codex" => "codex",
            ("cli", "gemini-cli", "gemini-cli-generative-ai", "gemini") if platform == "gemini" => {
                "gemini"
            }
            ("desktop", _, adapter, "messages")
                if adapter == format!("{platform}-desktop-messages") =>
            {
                "claude"
            }
            ("desktop", _, adapter, "responses")
                if adapter == format!("{platform}-desktop-responses") =>
            {
                "codex"
            }
            ("desktop", _, _, _) => return Err("desktopAdapterMissing"),
            _ => return Err("unsupportedTarget"),
        };
        let desktop = target.kind == "desktop";
        if desktop
            && target
                .lifecycle
                .as_ref()
                .and_then(|l| l.desktop.as_ref())
                .is_none()
        {
            return Err("desktopAdapterMissing");
        }
        let store = if desktop {
            if !target.runtimes.is_empty() {
                return Err("desktopAdapterMissing");
            }
            root.join("clients").join(format!("desktop-{platform}"))
        } else {
            let artifact = target.artifact.as_ref().ok_or("invalidManifest")?;
            let mut identity = Sha256::new();
            for item in [
                platform,
                &target.version,
                &target.adapter,
                &artifact.sha256,
                std::env::consts::OS,
                std::env::consts::ARCH,
            ] {
                identity.update(item);
                identity.update([0]);
            }
            if platform == "gemini" {
                let [runtime] = target.runtimes.as_slice() else {
                    return Err("unsupportedTarget");
                };
                if runtime.id != "node" || semver::Version::parse(&runtime.version).is_err() {
                    return Err("unsupportedTarget");
                }
                identity.update(&runtime.artifact.sha256);
            } else if !target.runtimes.is_empty() {
                return Err("unsupportedTarget");
            }
            let mut executable_count = 0;
            let mut packages = 0;
            for record in target
                .artifact
                .iter()
                .chain(target.runtimes.iter().map(|r| &r.artifact))
            {
                let layout = record.install.as_ref().ok_or("unsupportedTarget")?;
                identity.update(serde_json::to_vec(layout).map_err(|_| "invalidManifest")?);
                match layout {
                    InstallFile::ExtractPackage => packages += 1,
                    _ => executable_count += 1,
                }
            }
            if executable_count != 1 || packages != usize::from(platform == "gemini") {
                return Err("invalidManifest");
            }
            root.join("clients")
                .join(format!("{:x}", identity.finalize()))
        };
        let protocol = target.connection.protocol.clone();
        Ok(Self {
            target,
            platform: platform.into(),
            engine,
            binding: std::sync::Mutex::new((model, protocol)),
            last_probe: std::sync::Mutex::new(Value::Null),
            store,
            search: Search::current(),
            selected: Default::default(),
            pending_config: Default::default(),
            profile,
            cache: root.join("artifacts"),
        })
    }

    fn bin_name(&self) -> String {
        format!(
            "{}{}",
            if self.engine == "gemini" {
                "node"
            } else {
                &self.platform
            },
            std::env::consts::EXE_SUFFIX
        )
    }

    pub fn probe_observation(&self) -> Value {
        self.last_probe.lock().unwrap().clone()
    }

    pub async fn inspect(&self) -> Inspection {
        let user_config = self.config_observation();
        let mut cached = Vec::new();
        for artifact in self
            .target
            .artifact
            .iter()
            .chain(self.target.runtimes.iter().map(|r| &r.artifact))
        {
            cached.push(self.cached(&artifact.sha256).await.is_ok());
        }
        let observed = self.discover().await;
        let installed_client = observed.as_ref().ok().and_then(|c| c.clone());
        let installed = observed.and_then(|client| self.compatible(client.as_ref()));
        Inspection {
            os: std::env::consts::OS,
            arch: std::env::consts::ARCH,
            system_installer: self.uses_system_installer(),
            needs_artifacts: self.needs_artifacts(installed, installed_client.as_ref()),
            needs_upgrade: installed == Err("upgradeRequired"),
            compatible_minimum: self
                .target
                .lifecycle
                .as_ref()
                .map_or(&self.target.version, |l| &l.minimum)
                .clone(),
            compatible_maximum: self
                .target
                .lifecycle
                .as_ref()
                .map_or(&self.target.version, |l| &l.maximum)
                .clone(),
            terminal_visible: installed_client
                .as_ref()
                .filter(|_| self.target.kind == "cli")
                .map(|c| self.on_path(c)),
            installed_client,
            kind: self.target.kind.clone(),
            product: self.target.product.clone(),
            required_version: self.target.version.clone(),
            verified_installation: installed.ok(),
            installation_error: installed.err(),
            profile_file_present: user_config["present"] == true,
            user_config,
            verified_artifacts: cached,
        }
    }

    fn needs_artifacts(&self, installed: Result<bool>, client: Option<&Client>) -> bool {
        match installed {
            Ok(false) => {
                self.target.kind == "cli"
                    && (!self.uses_system_installer() || self.channel_enabled("native"))
            }
            Err("upgradeRequired") => client.is_some_and(|c| c.source == "managed"),
            _ => false,
        }
    }

    pub async fn download(
        &self,
        log: &Diagnostics,
        progress: &artifacts::Progress<'_>,
    ) -> Result<()> {
        let _guard = self.lock()?;
        let client = self.discover().await?;
        let installed = self.compatible(client.as_ref());
        if !self.needs_artifacts(installed, client.as_ref()) {
            return match installed {
                Ok(_) | Err("upgradeRequired") => Ok(()),
                Err(code) => Err(code),
            };
        }
        for artifact in self
            .target
            .artifact
            .iter()
            .chain(self.target.runtimes.iter().map(|r| &r.artifact))
        {
            artifacts::fetch(artifact, &self.cache, log, progress).await?;
        }
        Ok(())
    }

    async fn cached(&self, sha: &str) -> Result<PathBuf> {
        if sha.len() != 64 || !sha.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err("invalidManifest");
        }
        let file = self.cache.join(sha);
        if artifacts::digest(&file).await? != sha {
            return Err("digestMismatch");
        }
        Ok(file)
    }

    async fn apply_file(&self, artifact: &Artifact, files: &Path, binary: &Path) -> Result<()> {
        let archive = self.cached(&artifact.sha256).await?;
        match artifact.install.as_ref().ok_or("unsupportedTarget")? {
            InstallFile::CopyExecutable => {
                let mut dst = fs::File::create_new(binary).map_err(artifacts::write_error)?;
                std::io::copy(
                    &mut fs::File::open(archive).map_err(|_| "artifactRead")?,
                    &mut dst,
                )
                .map_err(artifacts::write_error)?;
            }
            InstallFile::ExtractExecutable { member } => {
                if member.len() > 255
                    || member.split('/').any(|p| {
                        p.is_empty()
                            || !p.as_bytes()[0].is_ascii_alphanumeric()
                            || !p
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
                    })
                {
                    return Err("invalidManifest");
                }
                artifacts::extract_member(&archive, member, binary).await?;
            }
            InstallFile::ExtractPackage => artifacts::unpack_package(&archive, files)?,
        }
        Ok(())
    }

    pub async fn install(&self, log: &Diagnostics) -> Result<()> {
        let _guard = self.lock()?;
        if self.detected().await? {
            return Ok(());
        }
        if self.target.kind == "desktop" {
            desktop::change(&self.search, &self.target, None).await?;
            return self.require_compatible().await;
        }
        if self.search.system && self.target.lifecycle.is_some() {
            fs::write(self.terminal_journal(), self.target.product.as_bytes())
                .map_err(|_| "terminalEntry")?;
        }
        if self.uses_system_installer() {
            self.fresh_cli().await?;
            self.bind_instance().await?;
            return Ok(());
        }
        if self.target.lifecycle.is_some() && !self.channel_enabled("managed") {
            return Err("updateUnavailable");
        }
        self.prepare_store(&self.store, None, log).await?;
        if self.search.system && self.channel_enabled("managed") {
            self.bind_instance().await?;
        }
        Ok(())
    }

    async fn prepare_store(
        &self,
        destination: &Path,
        previous: Option<&Client>,
        log: &Diagnostics,
    ) -> Result<()> {
        let parent = destination.parent().ok_or("artifactWrite")?;
        fs::create_dir_all(parent).map_err(|_| "artifactWrite")?;
        let stage = tempfile::tempdir_in(parent).map_err(|_| "artifactWrite")?;
        let files = stage.path().join("files");
        fs::create_dir(&files).map_err(|_| "artifactWrite")?;
        let binary = files.join(self.bin_name());
        for artifact in self
            .target
            .artifact
            .iter()
            .chain(self.target.runtimes.iter().map(|r| &r.artifact))
        {
            self.apply_file(artifact, &files, &binary).await?;
        }
        artifacts::executable(&binary)?;
        let probe = tempfile::tempdir().map_err(|_| "artifactWrite")?;
        let mut cmd = self.version_command(&files, probe.path());
        cmd.arg("--version");
        let output = run_probe(cmd, Duration::from_secs(25), log, &self.last_probe).await?;
        if !output
            .split_whitespace()
            .any(|s| s.trim_start_matches('v') == self.target.version)
        {
            return Err("versionMismatch");
        }
        fs::write(stage.path().join("digest"), artifacts::tree_hash(&files)?)
            .map_err(|_| "artifactWrite")?;
        fs::write(stage.path().join("client.json"),json!({"product":self.target.product,"kind":self.target.kind,"version":self.target.version}).to_string()).map_err(|_|"artifactWrite")?;
        let current = self.discover().await?;
        if self.compatible(current.as_ref()) == Ok(true) {
            return Ok(());
        }
        if current.as_ref() != previous {
            return Err("instanceChanged");
        }
        if previous.is_some() {
            let backup = destination.with_extension(format!("{}.previous", self.platform));
            fs::rename(destination, &backup).map_err(|_| "updaterBlocked")?;
            if fs::rename(stage.path(), destination).is_err() {
                fs::rename(&backup, destination).map_err(|_| "managedRecovery")?;
                return Err("artifactWrite");
            }
            fs::remove_dir_all(backup).map_err(|_| "managedRecovery")?;
        } else {
            fs::rename(stage.path(), destination).map_err(|_| "artifactWrite")?;
        }
        Ok(())
    }

    pub fn model(&self) -> String {
        self.binding.lock().unwrap().0.clone()
    }

    pub fn protocol(&self) -> String {
        self.binding.lock().unwrap().1.clone()
    }

    pub fn protocols(&self) -> Vec<&str> {
        vec![&self.target.connection.protocol]
    }

    pub fn bind(&self, model: &str, protocol: &str) -> Result<()> {
        if !self.protocols().contains(&protocol) {
            return Err("unsupportedProtocol");
        }
        *self.binding.lock().unwrap() = (model.into(), protocol.into());
        Ok(())
    }

    #[cfg(test)]
    pub fn configure(&self) -> Result<()> {
        self.prepare_config(None)
    }

    fn version_command(&self, files: &Path, home: &Path) -> Command {
        let mut cmd = Command::new(files.join(self.bin_name()));
        if self.engine == "gemini" {
            cmd.arg(files.join("package/bundle/gemini.js"));
        }
        cmd.env_clear();
        for name in [
            "SystemRoot",
            "SystemDrive",
            "WINDIR",
            "COMSPEC",
            "PATHEXT",
            "PATH",
            "TEMP",
            "TMP",
            "TMPDIR",
            "LANG",
            "LC_ALL",
            "HTTPS_PROXY",
            "HTTP_PROXY",
            "NO_PROXY",
            "https_proxy",
            "http_proxy",
            "no_proxy",
            "SSL_CERT_FILE",
            "TERM",
            "DISPLAY",
            "XAUTHORITY",
            "WAYLAND_DISPLAY",
            "XDG_RUNTIME_DIR",
            "DBUS_SESSION_BUS_ADDRESS",
        ] {
            if let Some(value) = std::env::var_os(name) {
                cmd.env(name, value);
            }
        }
        cmd.env("HOME", home)
            .env("USERPROFILE", home)
            .env("XDG_CONFIG_HOME", home.join(".config"))
            .current_dir(home);
        cmd
    }

    pub async fn verify(&self, key: &str, log: &Diagnostics) -> Result<()> {
        let instance = self.bound_instance().await?;
        let cwd = if self.engine == "gemini" {
            let home = self.user_home()?;
            fs::create_dir_all(home).map_err(|_| "profileWrite")?;
            tempfile::tempdir_in(home)
        } else {
            tempfile::tempdir()
        }
        .map_err(|_| "profileWrite")?;
        let _lock = self.lock()?;
        self.check_environment()?;
        let applied = self.apply_config()?;
        let mut active_key = if self.engine == "gemini" {
            None
        } else {
            user_config::ActiveKey::bind(&self.platform, key)?
        };
        let mut binding = if self.engine == "gemini" {
            let receipt = self.prepare_gemini_marker()?;
            Some((
                receipt,
                self.gemini_binding(&instance, key, "prepare").await?,
            ))
        } else {
            None
        };
        let mut cmd = self.normal_command(&instance)?;
        cmd.current_dir(cwd.path());
        let model = self.model();
        log.write(
            "INFO",
            "skill.probe",
            format_args!(
                "验证 {}，协议={}，客户端模型={}",
                self.platform,
                self.protocol(),
                super::models::diagnostic_name(&model, key)
            ),
        );
        let prompt = "Reply with only the word OK.";
        match self.engine {
            "codex" => {
                cmd.args([
                    "exec",
                    "--ephemeral",
                    "--skip-git-repo-check",
                    "--sandbox",
                    "read-only",
                    "--json",
                    prompt,
                ]);
            }
            "claude" => {
                cmd.args([
                    "-p",
                    prompt,
                    "--output-format",
                    "json",
                    "--tools",
                    "",
                    "--no-session-persistence",
                    "--strict-mcp-config",
                ]);
            }
            "gemini" => {
                let empty_dir = cwd.path().join("work");
                let policy = cwd.path().join("probe.toml");
                fs::create_dir(&empty_dir).map_err(|_| "profileWrite")?;
                fs::write(
                    &policy,
                    "[[rule]]\ntoolName = \"*\"\ndecision = \"deny\"\npriority = 999\n",
                )
                .map_err(|_| "profileWrite")?;
                cmd.current_dir(empty_dir)
                    .env("GEMINI_CLI_TRUST_WORKSPACE", "true")
                    .arg("--policy")
                    .arg(policy);
                cmd.args([
                    // 仅信任上方 tempdir 创建的探针目录。正常启动使用独立参数。
                    "--skip-trust",
                    "-p",
                    prompt,
                    "--output-format",
                    "json",
                ]);
            }
            _ => return Err("unsupportedTarget"),
        }
        let output = run_probe(cmd, Duration::from_secs(90), log, &self.last_probe).await?;
        let nonempty = |v: &Value| v.as_str().is_some_and(|s| !s.trim().is_empty());
        let valid = if self.engine == "codex" {
            let events = output
                .lines()
                .filter_map(|s| serde_json::from_str::<Value>(s).ok())
                .collect::<Vec<_>>();
            events.iter().any(|v| v["type"] == "turn.completed")
                && events.iter().any(|v| {
                    v["type"] == "item.completed"
                        && v["item"]["type"] == "agent_message"
                        && nonempty(&v["item"]["text"])
                })
        } else {
            let result: Value = serde_json::from_str(&output).map_err(|_| "probeResponse")?;
            if self.engine == "gemini" {
                result["error"].is_null() && nonempty(&result["response"])
            } else {
                result["type"] == "result"
                    && result["subtype"] == "success"
                    && result["is_error"] != true
                    && nonempty(&result["result"])
            }
        };
        if !valid {
            return Err("probeResponse");
        }
        self.check_user_connection()?;
        if let Some((receipt, process)) = binding.take() {
            user_config::finish_binding(process).await?;
            receipt.commit();
        }
        if let Some(active) = &mut active_key {
            active.commit();
        }
        applied.commit();
        self.pending_config.lock().unwrap().take();
        Ok(())
    }

    pub async fn launch(&self, dir: Option<&Path>) -> Result<()> {
        let instance = self.bound_instance().await?;
        self.check_environment()?;
        self.check_user_connection()?;
        let mut cmd = self.normal_command(&instance)?;
        if let Some(path) = dir {
            if !path.is_absolute() || !path.is_dir() {
                return Err("launch");
            }
            cmd.current_dir(path);
        }
        if self.target.kind == "desktop" {
            return cmd.spawn().map(|_| ()).map_err(|_| "launch");
        }
        #[cfg(windows)]
        cmd.creation_flags(0x00000010);
        #[cfg(target_os = "linux")]
        {
            let spec = cmd.as_std();
            let mut terminal = Command::new("x-terminal-emulator");
            terminal
                .arg("-e")
                .arg(spec.get_program())
                .args(spec.get_args());
            for (k, v) in spec.get_envs() {
                match v {
                    Some(v) => {
                        terminal.env(k, v);
                    }
                    None => {
                        terminal.env_remove(k);
                    }
                }
            }
            if let Some(cwd) = spec.get_current_dir() {
                terminal.current_dir(cwd);
            }
            cmd = terminal;
        }
        #[cfg(target_os = "macos")]
        {
            return self.open_terminal(cmd.as_std());
        }
        #[allow(unreachable_code)]
        cmd.spawn().map(|_| ()).map_err(|_| "launch")
    }
    #[cfg(target_os = "macos")]
    fn open_terminal(&self, cmd: &std::process::Command) -> Result<()> {
        use std::io::Write;
        use std::os::unix::fs::PermissionsExt;
        fn quote(value: &std::ffi::OsStr) -> Result<String> {
            Ok(format!(
                "'{}'",
                value.to_str().ok_or("launch")?.replace('\'', "'\\''")
            ))
        }
        let mut body = format!(
            "#!/bin/sh\nset -eu\n/bin/rm -f -- \"$0\"\ncd {}\nexec {}",
            quote(cmd.get_current_dir().ok_or("launch")?.as_os_str())?,
            quote(cmd.get_program())?
        );
        for arg in cmd.get_args() {
            body.push(' ');
            body.push_str(&quote(arg)?);
        }
        fs::create_dir_all(&self.profile).map_err(|_| "launch")?;
        let mut script = tempfile::Builder::new()
            .prefix("launch-")
            .suffix(".command")
            .tempfile_in(&self.profile)
            .map_err(|_| "launch")?;
        script.write_all(body.as_bytes()).map_err(|_| "launch")?;
        fs::set_permissions(script.path(), fs::Permissions::from_mode(0o700))
            .map_err(|_| "launch")?;
        let (_file, path) = script.keep().map_err(|_| "launch")?;
        if !std::process::Command::new("/usr/bin/open")
            .args(["-a", "Terminal"])
            .arg(path)
            .status()
            .map_err(|_| "launch")?
            .success()
        {
            return Err("launch");
        }
        Ok(())
    }
}

async fn bounded_output(pipe: impl tokio::io::AsyncRead + Unpin) -> Result<Vec<u8>> {
    use tokio::io::AsyncReadExt;
    const LIMIT: u64 = 1024 * 1024;
    let mut bytes = Vec::new();
    pipe.take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(|_| "probeResponse")?;
    if bytes.len() as u64 > LIMIT {
        return Err("probeResponse");
    }
    Ok(bytes)
}

async fn run_probe(
    mut command: Command,
    timeout: Duration,
    log: &Diagnostics,
    observation: &std::sync::Mutex<Value>,
) -> Result<String> {
    *observation.lock().unwrap() = Value::Null;
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| "clientStart")?;
    let stdout = child.stdout.take().ok_or("clientStart")?;
    let stderr = child.stderr.take().ok_or("clientStart")?;
    let (status, out, err) = tokio::time::timeout(timeout, async {
        tokio::try_join!(
            async { child.wait().await.map_err(|_| "clientExit") },
            bounded_output(stdout),
            bounded_output(stderr)
        )
    })
    .await
    .map_err(|_| "probeTimeout")??;
    let stdout = String::from_utf8_lossy(&out);
    let stderr = String::from_utf8_lossy(&err);
    // 正常退出时以最终 JSON 结果为准，事件流之前可能出现已自行恢复的错误。
    let structured = if status.success() {
        serde_json::from_str::<Value>(&stdout)
            .ok()
            .and_then(error_field)
    } else {
        probe_error(&stdout).or_else(|| probe_error(&stderr))
    };
    if !status.success() || structured.is_some() {
        let (hint, cause) = classify_probe(status.code(), structured.as_ref(), &stderr);
        log.write(
            "WARN",
            "skill.probe",
            format_args!(
                "客户端退出码={:?}，服务状态线索={hint:?}，结构化错误={}，原因={cause}",
                status.code(),
                structured.is_some()
            ),
        );
        *observation.lock().unwrap() = json!({"exitCode":status.code(),"serviceStatus":hint,"structured":structured.is_some(),"stdoutBytes":out.len(),"stderrBytes":err.len()});
        if cause == "geminiKeyGroup" {
            log.write(
                "WARN",
                "skill.probe",
                format_args!("网关明确拒绝当前 Key 分组访问 Gemini 接口"),
            );
        }
        return Err(cause);
    }
    String::from_utf8(out).map_err(|_| "probeResponse")
}

// Gemini 可能把最终 JSON 放在 stderr 的多行堆栈之后，Codex 使用逐行 JSON。
fn error_field(mut event: Value) -> Option<Value> {
    if !event["error"].is_null() {
        Some(event["error"].take())
    } else if event["type"] == "error" || event["is_error"] == true {
        Some(event)
    } else {
        None
    }
}

fn probe_error(stream: &str) -> Option<Value> {
    let extract = |text: &str| serde_json::from_str(text).ok().and_then(error_field);
    extract(stream.trim())
        .or_else(|| {
            stream
                .rfind("\n{")
                .and_then(|i| extract(stream[i..].trim()))
        })
        .or_else(|| {
            stream
                .lines()
                .rev()
                .filter(|s| s.starts_with('{'))
                .find_map(extract)
        })
}

fn classify_probe(
    exit: Option<i32>,
    error: Option<&Value>,
    stderr: &str,
) -> (Option<u16>, &'static str) {
    let detail = error.map(Value::to_string).unwrap_or_default();
    let detail = if detail.is_empty() { stderr } else { &detail };
    let text = detail.to_ascii_lowercase();
    let (hint, category) = super::pi::error_hints(detail);
    let status = error
        .and_then(|e| {
            let code = &e["code"];
            code.as_u64()
                .and_then(|n| u16::try_from(n).ok())
                .or_else(|| code.as_str()?.parse::<u16>().ok())
        })
        .filter(|n| (400..600).contains(n))
        .or(hint);
    let cause = if text.contains("api key group platform is not gemini") {
        "geminiKeyGroup"
    } else if exit == Some(55)
        && stderr.contains("Gemini CLI is not running in a trusted directory")
    {
        "geminiWorkspaceTrust"
    } else if category == "额度不足" || status == Some(402) {
        "probeQuota"
    } else if category == "密钥无效" || text.contains("api key not valid") || status == Some(401)
    {
        "probeAuth"
    } else if status == Some(403) {
        "probePermission"
    } else if matches!(category, "模型未找到" | "模型通道不可用")
        || text.contains("model is not supported")
        || text.contains("not supported for generatecontent")
    {
        "probeModel"
    } else if matches!(status, Some(408 | 429 | 500..=599))
        || matches!(category, "请求超时" | "请求受限")
        || [
            "econnreset",
            "econnrefused",
            "eai_again",
            "connection reset by peer",
        ]
        .iter()
        .any(|marker| text.contains(marker))
    {
        "probeTransient"
    } else if status == Some(400) || text.contains("invalid_argument") {
        "probeRequest"
    } else {
        "clientExit"
    };
    (status, cause)
}

#[cfg(test)]
mod probe_tests {
    use super::*;

    #[test]
    fn gemini_status_comes_from_the_report_on_either_os() {
        let stream = "stack trace\n  status: 400\n}\n{\n  \"error\": {\"code\": 400, \"message\": \"API key group platform is not gemini\"}\n}\n";
        let error = probe_error(stream).unwrap();
        for exit in [400, 144] {
            assert_eq!(
                classify_probe(Some(exit), Some(&error), ""),
                (Some(400), "geminiKeyGroup")
            );
        }
        assert_eq!(classify_probe(Some(400), None, ""), (None, "clientExit"));
    }

    #[test]
    fn separates_model_recovery_from_account_and_service_errors() {
        for (status, message, cause) in [
            (400, "model_not_found", "probeModel"),
            (400, "invalid request", "probeRequest"),
            (401, "rejected", "probeAuth"),
            (403, "denied", "probePermission"),
            (429, "insufficient_quota", "probeQuota"),
            (429, "try later", "probeTransient"),
            (503, "unavailable", "probeTransient"),
        ] {
            assert_eq!(
                classify_probe(None, Some(&json!({"code":status,"message":message})), "").1,
                cause
            );
        }
        assert!(probe_error(r#"{"response":"OK","error":null}"#).is_none());
    }
}
