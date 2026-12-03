mod catalog;
mod host;
mod storage;
mod terminal;
#[cfg(test)]
mod tests;

use async_trait::async_trait;
use host::{Candidate, Host, SystemHost};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

type Result<T> = std::result::Result<T, String>;
static NEXT_TASK: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolId {
    Claude,
    Codex,
}
impl ToolId {
    fn id(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
        }
    }
    fn index(self) -> usize {
        match self {
            Self::Claude => 0,
            Self::Codex => 1,
        }
    }
    fn binary(self, windows: bool) -> &'static str {
        match (self, windows) {
            (Self::Claude, true) => "claude.exe",
            (Self::Claude, false) => "claude",
            (Self::Codex, true) => "codex.exe",
            (Self::Codex, false) => "codex",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Idle,
    Checking,
    Found,
    Missing,
    Incompatible,
    Protected,
    Downloading,
    Checksum,
    Installing,
    Verifying,
    Installed,
    Failed,
    Cancelled,
    Stopping,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    tool: ToolId,
    status: Status,
    task_id: u64,
    active: bool,
    can_install: bool,
    path: Option<String>,
    version: Option<String>,
    source: Option<String>,
    existing_path: Option<String>,
    message: String,
    downloaded: u64,
    total: Option<u64>,
    install_directory: String,
    terminal_ready: bool,
}

struct Slot {
    snapshot: Snapshot,
    cancel: Arc<AtomicBool>,
}

#[derive(Clone)]
pub struct Progress {
    slot: Arc<Mutex<Slot>>,
    cancel: Arc<AtomicBool>,
}
impl Progress {
    fn phase(&self, status: Status, message: &str) {
        let mut slot = self.slot.lock().unwrap();
        if self.cancel.load(Ordering::SeqCst) {
            slot.snapshot.status = Status::Stopping;
            slot.snapshot.message = "正在安全停止".into();
        } else {
            slot.snapshot.status = status;
            slot.snapshot.message = message.into();
        }
    }
    fn download(&self, downloaded: u64, total: Option<u64>) {
        let mut slot = self.slot.lock().unwrap();
        slot.snapshot.downloaded = downloaded;
        slot.snapshot.total = total;
    }
    fn check(&self) -> Result<()> {
        if self.cancel.load(Ordering::SeqCst) {
            Err("已取消安装".into())
        } else {
            Ok(())
        }
    }
    async fn wait_cancel(&self) {
        while !self.cancel.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
}

#[async_trait]
trait Source: Send + Sync {
    async fn artifact(&self, tool: ToolId) -> Result<catalog::Artifact>;
    async fn download(
        &self,
        artifact: &catalog::Artifact,
        output: &Path,
        progress: &Progress,
    ) -> Result<()>;
}

struct OfficialSource {
    client: reqwest::Client,
}
impl OfficialSource {
    fn new() -> Result<Self> {
        let client = reqwest::Client::builder()
            .user_agent("TokenMatrix-ToolInstaller/0.1")
            .https_only(true)
            .connect_timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                let trusted = [
                    "storage.googleapis.com",
                    "api.github.com",
                    "github.com",
                    "release-assets.githubusercontent.com",
                    "objects.githubusercontent.com",
                ];
                if attempt.previous().len() >= 5
                    || attempt.url().scheme() != "https"
                    || !trusted.contains(&attempt.url().host_str().unwrap_or(""))
                {
                    attempt.error("不受信任的下载重定向")
                } else {
                    attempt.follow()
                }
            }))
            .build()
            .map_err(|_| "无法初始化官方下载连接")?;
        Ok(Self { client })
    }
    async fn metadata(&self, url: &str) -> Result<String> {
        let mut response = self
            .client
            .get(url)
            .timeout(Duration::from_secs(30))
            .send()
            .await
            .map_err(|_| "无法连接官方发布源，请检查网络后重试")?
            .error_for_status()
            .map_err(|_| "官方发布源暂不可用，请稍后重试")?;
        let mut body = vec![];
        while let Some(chunk) = response.chunk().await.map_err(|_| "读取官方发布信息失败")?
        {
            if body.len() + chunk.len() > 2 * 1024 * 1024 {
                return Err("官方发布信息超出大小限制".into());
            }
            body.extend_from_slice(&chunk);
        }
        String::from_utf8(body).map_err(|_| "官方发布信息编码无效".into())
    }
}
#[async_trait]
impl Source for OfficialSource {
    async fn artifact(&self, tool: ToolId) -> Result<catalog::Artifact> {
        let mut target = catalog::platform(tool, std::env::consts::OS, std::env::consts::ARCH)?;
        if tool == ToolId::Claude && cfg!(target_env = "musl") && cfg!(target_os = "linux") {
            target.push_str("-musl");
        }
        if tool == ToolId::Claude {
            let release = self
                .metadata(&format!("{}/latest", catalog::CLAUDE_ROOT))
                .await?
                .trim()
                .to_string();
            catalog::version(&release)?;
            let text = self
                .metadata(&format!("{}/{release}/manifest.json", catalog::CLAUDE_ROOT))
                .await?;
            let manifest = serde_json::from_str(&text).map_err(|_| "Claude 官方清单格式无效")?;
            catalog::claude_artifact(&release, &manifest, &target)
        } else {
            let text = self.metadata(catalog::CODEX_RELEASE).await?;
            let manifest = serde_json::from_str(&text).map_err(|_| "Codex 官方发布格式无效")?;
            catalog::codex_artifact(&manifest, &target)
        }
    }
    async fn download(
        &self,
        artifact: &catalog::Artifact,
        output: &Path,
        progress: &Progress,
    ) -> Result<()> {
        let mut response = tokio::select! {
            _ = progress.wait_cancel() => return Err("已取消安装".into()),
            result = self.client.get(&artifact.url).timeout(Duration::from_secs(600)).send() => result.map_err(|_| "下载连接失败，需要重新下载")?.error_for_status().map_err(|_| "官方下载暂不可用，请重试")?,
        };
        let total = response.content_length();
        if total.is_some_and(|total| total != artifact.size) {
            return Err("下载文件大小与官方清单不一致".into());
        }
        let mut file = fs::File::create(output).map_err(|_| "无法创建下载暂存文件")?;
        let mut count = 0;
        progress.download(0, total);
        loop {
            let chunk = tokio::select! {
                _ = progress.wait_cancel() => return Err("已取消安装".into()),
                chunk = response.chunk() => chunk.map_err(|_| "网络中断，需要重新下载")?,
            };
            let Some(chunk) = chunk else { break };
            count += chunk.len() as u64;
            if count > artifact.size || count > storage::MAX_BINARY {
                return Err("下载制品超出大小限制".into());
            }
            file.write_all(&chunk)
                .map_err(|_| "下载写入失败，请检查磁盘空间")?;
            progress.download(count, total);
        }
        file.sync_all().map_err(|_| "无法保存下载文件".to_string())
    }
}

#[derive(Clone)]
pub struct Tools {
    root: PathBuf,
    slots: [Arc<Mutex<Slot>>; 2],
    allowed: [bool; 2],
    host: Arc<dyn Host>,
    source: Arc<dyn Source>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum Action {
    Detect {},
    Install {},
    Snapshot {},
    Cancel {
        #[serde(rename = "taskId")]
        task_id: u64,
    },
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    tool: ToolId,
    action: Action,
}

impl Tools {
    pub fn new(root: PathBuf) -> Result<Self> {
        // 开发构建只能验证 Claude，且环境变量只能进一步收紧，不能放开 Codex。
        let claude_only = cfg!(debug_assertions)
            || std::env::var("AGENT_INIT_VALIDATION_TOOLS").is_ok_and(|v| v == "claude");
        Self::with_dependencies(
            root,
            [true, !claude_only],
            Arc::new(SystemHost),
            Arc::new(OfficialSource::new()?),
        )
    }
    fn with_dependencies(
        root: PathBuf,
        allowed: [bool; 2],
        host: Arc<dyn Host>,
        source: Arc<dyn Source>,
    ) -> Result<Self> {
        let slots = [ToolId::Claude, ToolId::Codex].map(|tool| {
            Arc::new(Mutex::new(Slot {
                cancel: Arc::new(AtomicBool::new(false)),
                snapshot: Snapshot {
                    tool,
                    status: if allowed[tool.index()] {
                        Status::Idle
                    } else {
                        Status::Protected
                    },
                    task_id: 0,
                    active: false,
                    can_install: false,
                    path: None,
                    version: None,
                    source: None,
                    existing_path: None,
                    message: if allowed[tool.index()] {
                        "等待检测"
                    } else {
                        "本次验证保护 Codex，不调用或修改本机 Codex"
                    }
                    .into(),
                    downloaded: 0,
                    total: None,
                    terminal_ready: false,
                    install_directory: root
                        .join("installs")
                        .join(tool.id())
                        .to_string_lossy()
                        .into_owned(),
                },
            }))
        });
        let this = Self {
            root,
            slots,
            allowed,
            host,
            source,
        };
        // 只清理本应用已存在的暂存，不创建目录、不扫描受保护工具。
        for tool in [ToolId::Claude, ToolId::Codex] {
            if this.allowed[tool.index()] {
                let stage = this.root.join("staging").join(tool.id());
                if stage.exists() {
                    storage::remove_owned(&this.root, &stage)?;
                }
            }
        }
        Ok(this)
    }
    fn snapshot(&self, tool: ToolId) -> Snapshot {
        self.slots[tool.index()].lock().unwrap().snapshot.clone()
    }

    pub fn request(&self, request: Request) -> Result<Snapshot> {
        let tool = request.tool;
        if !self.allowed[tool.index()] {
            return Ok(self.snapshot(tool));
        }
        let slot = &self.slots[tool.index()];
        let mut entry = slot.lock().unwrap();
        match request.action {
            Action::Snapshot {} => Ok(entry.snapshot.clone()),
            Action::Cancel { task_id } => {
                if entry.snapshot.task_id != task_id {
                    return Err("任务已更新，请刷新后再操作".into());
                }
                if entry.snapshot.active {
                    entry.cancel.store(true, Ordering::SeqCst);
                    entry.snapshot.status = Status::Stopping;
                    entry.snapshot.message = "正在安全停止".into();
                }
                Ok(entry.snapshot.clone())
            }
            action => {
                if entry.snapshot.active {
                    return Err("此工具已有任务正在进行".into());
                }
                let install = matches!(action, Action::Install {});
                if install && !entry.snapshot.can_install {
                    return Err("请先检测工具，仅未安装或不兼容时可以安装".into());
                }
                entry.snapshot.active = true;
                entry.snapshot.task_id = NEXT_TASK.fetch_add(1, Ordering::SeqCst);
                entry.snapshot.status = Status::Checking;
                entry.snapshot.message = "正在检测已有安装".into();
                entry.snapshot.downloaded = 0;
                entry.snapshot.total = None;
                entry.snapshot.path = None;
                entry.snapshot.version = None;
                entry.snapshot.source = None;
                entry.snapshot.existing_path = None;
                entry.cancel = Arc::new(AtomicBool::new(false));
                let progress = Progress {
                    slot: slot.clone(),
                    cancel: entry.cancel.clone(),
                };
                let snapshot = entry.snapshot.clone();
                let this = self.clone();
                tauri::async_runtime::spawn(async move {
                    this.run(tool, install, progress).await;
                });
                Ok(snapshot)
            }
        }
    }

    async fn detect(&self, tool: ToolId) -> Result<Option<(Candidate, String)>> {
        let mut candidates = host::managed_candidates(&self.root, tool)?;
        candidates.extend(self.host.candidates(tool)?);
        let mut incompatible = None;
        let mut failure = None;
        for candidate in candidates {
            match self.host.version(tool, &candidate).await {
                Ok(version) if catalog::compatible(tool, &version) => {
                    return Ok(Some((candidate, version)));
                }
                Ok(version) => {
                    if incompatible.is_none() {
                        incompatible = Some((candidate, version));
                    }
                }
                Err(error) => {
                    if failure.is_none() {
                        failure = Some(error);
                    }
                }
            }
        }
        // 执行失败不能伪装为未安装，即使另一个候选版本不兼容。
        if let Some(error) = failure {
            return Err(error);
        }
        Ok(incompatible)
    }

    fn detection_result(&self, tool: ToolId, found: Option<(Candidate, String)>) {
        let mut slot = self.slots[tool.index()].lock().unwrap();
        let snap = &mut slot.snapshot;
        if let Some((candidate, version)) = found {
            let compatible = catalog::compatible(tool, &version);
            snap.status = if compatible {
                Status::Found
            } else {
                Status::Incompatible
            };
            snap.path = Some(candidate.path.to_string_lossy().into_owned());
            snap.version = Some(version);
            snap.source = Some(candidate.source.into());
            snap.terminal_ready = compatible
                && (candidate.source != "managed"
                    || self.host.terminal_ready(&candidate.path).unwrap_or(false));
            snap.can_install = !compatible || !snap.terminal_ready;
            snap.message = if compatible {
                "已安装，服务未验证"
            } else {
                "已有版本不兼容，可另行安装，原版本将保留"
            }
            .into();
        } else {
            snap.status = Status::Missing;
            snap.path = None;
            snap.version = None;
            snap.source = None;
            snap.can_install = true;
            snap.terminal_ready = false;
            snap.message = "未找到工具，可以安装到应用专属目录".into();
        }
    }

    async fn run(&self, tool: ToolId, install: bool, progress: Progress) {
        let result = self.run_inner(tool, install, &progress).await;
        let stage = self.root.join("staging").join(tool.id());
        let cleanup = if stage.exists() {
            storage::remove_owned(&self.root, &stage)
        } else {
            Ok(())
        };
        let mut slot = progress.slot.lock().unwrap();
        slot.snapshot.active = false;
        match (result, cleanup) {
            (_, Err(error)) => {
                slot.snapshot.status = Status::Failed;
                slot.snapshot.message = error;
            }
            (Err(error), _) => {
                slot.snapshot.status = if progress.cancel.load(Ordering::SeqCst) {
                    Status::Cancelled
                } else {
                    Status::Failed
                };
                slot.snapshot.message = error;
                // 检测失败需要重新检测，安装失败可重试（重试仍会先检测）。
                if !install {
                    slot.snapshot.can_install = false;
                }
            }
            (Ok(()), _) if slot.snapshot.status == Status::Stopping => {
                if slot.snapshot.source.as_deref() == Some("managed")
                    && slot.snapshot.path.is_some()
                {
                    slot.snapshot.status = Status::Installed;
                    slot.snapshot.message = "安全停止完成；安装已提交，服务未验证".into();
                } else {
                    slot.snapshot.status = Status::Cancelled;
                    slot.snapshot.message = "已取消任务".into();
                }
            }
            _ => (),
        }
    }

    async fn run_inner(&self, tool: ToolId, install: bool, progress: &Progress) -> Result<()> {
        let found = tokio::select! {
            _ = progress.wait_cancel() => return Err("已取消检测".into()),
            result = self.detect(tool) => result?,
        };
        self.detection_result(tool, found);
        progress.check()?;
        let detected = self.snapshot(tool);
        if install && detected.status == Status::Found && !detected.terminal_ready {
            progress.phase(Status::Installing, "正在配置终端命令入口");
            let binary = PathBuf::from(detected.path.ok_or("工具路径缺失")?);
            self.host.register_terminal(&binary)?;
            let mut slot = progress.slot.lock().unwrap();
            slot.snapshot.terminal_ready = true;
            slot.snapshot.can_install = false;
            slot.snapshot.status = Status::Installed;
            slot.snapshot.message = "安装完成，重新打开终端即可使用".into();
            return Ok(());
        }
        if !install || !self.snapshot(tool).can_install {
            return Ok(());
        }
        {
            let mut slot = progress.slot.lock().unwrap();
            slot.snapshot.existing_path = slot.snapshot.path.clone();
        }
        progress.phase(Status::Checking, "正在读取官方发布信息");
        let artifact = tokio::select! {
            _ = progress.wait_cancel() => return Err("已取消安装".into()),
            result = self.source.artifact(tool) => result?,
        };
        catalog::version(&artifact.version)?;
        if !catalog::compatible(tool, &artifact.version) || artifact.size > storage::MAX_BINARY {
            return Err("官方制品不兼容或超出大小限制".into());
        }
        let stage = self.root.join("staging").join(tool.id());
        let cache_dir = self.root.join("cache");
        storage::ensure_owned(&self.root, &stage)?;
        storage::ensure_owned(&self.root, &cache_dir)?;
        fs::create_dir_all(&stage).map_err(|_| "无法创建安装暂存目录")?;
        fs::create_dir_all(&cache_dir).map_err(|_| "无法创建下载缓存目录")?;
        let cache = cache_dir.join(format!(
            "{}-{}-{}.bin",
            tool.id(),
            artifact.version,
            artifact.checksum
        ));
        storage::ensure_owned(&self.root, &cache)?;
        let cache_valid = if cache.is_file() {
            let path = cache.clone();
            let artifact = artifact.clone();
            tokio::task::spawn_blocking(move || storage::verify(&path, &artifact))
                .await
                .map_err(|_| "校验任务异常")?
                .is_ok()
        } else {
            false
        };
        if !cache_valid {
            storage::remove_owned(&self.root, &cache)?;
            progress.phase(Status::Downloading, "正在从官方下载；中断后需要重新下载");
            let partial = stage.join("download.part");
            self.source.download(&artifact, &partial, progress).await?;
            progress.check()?;
            progress.phase(Status::Checksum, "正在校验 SHA-256");
            let path = partial.clone();
            let check = artifact.clone();
            tokio::task::spawn_blocking(move || storage::verify(&path, &check))
                .await
                .map_err(|_| "校验任务异常")??;
            progress.check()?;
            fs::rename(&partial, &cache).map_err(|_| "保存已验证缓存失败")?;
        } else {
            progress.phase(Status::Checksum, "已复用通过 SHA-256 校验的缓存");
        }
        progress.check()?;
        progress.phase(Status::Installing, "正在安装到应用专属目录");
        let prepared = stage.join("prepared");
        fs::create_dir(&prepared).map_err(|_| "无法创建隔离安装目录")?;
        let binary = prepared.join(tool.binary(cfg!(windows)));
        let path = cache.clone();
        let check = artifact.clone();
        let target = binary.clone();
        tokio::task::spawn_blocking(move || storage::extract(&path, &check, &target))
            .await
            .map_err(|_| "解包任务异常")??;
        progress.check()?;
        progress.phase(Status::Verifying, "正在验证新工具路径与版本");
        let actual = self
            .host
            .version(tool, &Candidate::native(binary, "managed"))
            .await?;
        if actual != artifact.version || !catalog::compatible(tool, &actual) {
            return Err("安装后版本验证失败，未启用新安装".into());
        }
        progress.check()?;
        let destination = self
            .root
            .join("installs")
            .join(tool.id())
            .join(&artifact.version);
        storage::ensure_owned(&self.root, &destination)?;
        if destination.exists() {
            return Err("目标安装目录已存在，为保留原文件未覆盖；请检查该目录".into());
        }
        fs::create_dir_all(destination.parent().unwrap()).map_err(|_| "无法创建应用工具目录")?;
        // 提交窗口不响应中途取消，完成原子提交后明确呈现结果。
        storage::complete(&prepared)?;
        fs::rename(&prepared, &destination).map_err(|_| "安装提交失败，原有安装未改变")?;
        let committed = destination.join(tool.binary(cfg!(windows)));
        // 文件提交后即保留已安装事实，入口失败时重试只修复入口，不重新下载。
        {
            let mut slot = progress.slot.lock().unwrap();
            slot.snapshot.path = Some(committed.to_string_lossy().into_owned());
            slot.snapshot.source = Some("managed".into());
            slot.snapshot.version = Some(actual.clone());
        }
        self.host.register_terminal(&committed)?;
        let mut slot = progress.slot.lock().unwrap();
        slot.snapshot.terminal_ready = true;
        slot.snapshot.status = Status::Installed;
        slot.snapshot.path = Some(committed.to_string_lossy().into_owned());
        slot.snapshot.source = Some("managed".into());
        slot.snapshot.version = Some(actual);
        slot.snapshot.can_install = false;
        slot.snapshot.message = if progress.cancel.load(Ordering::SeqCst) {
            "安全停止完成；安装已提交，服务未验证"
        } else {
            "已安装，服务未验证"
        }
        .into();
        Ok(())
    }
}
