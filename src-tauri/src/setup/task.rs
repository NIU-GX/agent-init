use super::{Diagnostics, Result, catalog::Target, launch::VerifiedEntry, pi};
use serde::Serialize;
use serde_json::Value;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tokio::task::JoinHandle;
use zeroize::Zeroizing;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    id: String,
    status: &'static str,
    pub phase: &'static str,
    preparation: Option<&'static str>,
    needs_artifacts: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    downloaded: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    total: Option<u64>,
    message: &'static str,
    installed: bool,
    can_retry: bool,
}

pub struct Job {
    pub id: String,
    pub platform: String,
    pub target: Target,
    pub root: PathBuf,
    entry: Mutex<Option<VerifiedEntry>>,
    pub workspace: tempfile::TempDir,
    pub model: String,
    pub binary: PathBuf,
    pub instructions: String,
    pub candidates: Vec<Value>,
    pub log: Arc<Diagnostics>,
    state: Mutex<Snapshot>,
    cancel_signal: tokio::sync::watch::Sender<bool>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl Job {
    pub fn new(
        platform: String,
        target: Target,
        root: PathBuf,
        workspace: tempfile::TempDir,
        model: String,
        binary: PathBuf,
        instructions: String,
        candidates: Vec<Value>,
        log: Arc<Diagnostics>,
    ) -> Arc<Self> {
        let id = workspace
            .path()
            .file_name()
            .expect("任务临时目录")
            .to_string_lossy()
            .into_owned();
        Arc::new(Self {
            state: Mutex::new(Snapshot {
                id: id.clone(),
                status: "running",
                phase: "detect",
                preparation: None,
                needs_artifacts: None,
                downloaded: None,
                total: None,
                message: "正在读取平台安装步骤。",
                installed: false,
                can_retry: false,
            }),
            id,
            platform,
            target,
            root,
            entry: Default::default(),
            workspace,
            model,
            binary,
            instructions,
            candidates,
            log,
            cancel_signal: tokio::sync::watch::channel(false).0,
            worker: Mutex::new(None),
        })
    }
    pub fn snapshot(&self) -> Value {
        serde_json::to_value(self.state.lock().unwrap().clone()).expect("任务快照")
    }
    pub fn status(&self) -> &'static str {
        self.state.lock().unwrap().status
    }
    pub fn start(self: &Arc<Self>, key: Zeroizing<String>) {
        let mut worker = self.worker.lock().unwrap();
        let job = self.clone();
        {
            let mut state = self.state.lock().unwrap();
            state.status = "running";
            state.phase = "detect";
            state.preparation = None;
            state.needs_artifacts = None;
            state.downloaded = None;
            state.total = None;
            state.installed = false;
            state.message = "正在检查安装目标。";
            state.can_retry = false;
        }
        self.cancel_signal.send_replace(false);
        *worker = Some(tokio::spawn(async move {
            let result = pi::run_skill(&job, &key).await;
            let mut state = job.state.lock().unwrap();
            if state.status != "running" {
                return;
            }
            if let Err("cancelled") = result {
                state.status = "cancelled";
                state.can_retry = true;
                state.message = "任务已取消。";
                return;
            }
            if let Err(code) = result {
                drop(state);
                job.fail(code);
            }
        }));
    }
    pub fn fail(&self, code: &str) {
        let mut state = self.state.lock().unwrap();
        if state.status != "running" {
            return;
        }
        self.log.write(
            "WARN",
            "skill.result",
            format_args!("步骤={}，原因={code}", state.phase),
        );
        state.status = "failed";
        state.can_retry = code != "probeAuth";
        state.message = match code {
            "nativeCredentialUnavailable" => {
                "无法使用 Gemini 客户端的凭据存储，请检查原安装和目录权限。"
            }
            "configConflict" => "客户端配置已被修改或被环境变量覆盖，请检查当前连接设置后重试。",
            "profileWrite" => "无法读取或合并客户端的用户配置，请检查格式和写入权限。",
            "geminiNativeOnly" => {
                "普通 Gemini 入口目前仅支持原生协议。请使用允许 Gemini 原生接口的 Key。"
            }
            "unknownSource" => "找到了同名客户端，但无法核实安装来源。请检查原入口后重试。",
            "clientVersionFailed" | "discoveryFailed" | "discoveryTimeout" => {
                "读取客户端身份或版本失败，请检查权限后重试。"
            }
            "versionTooNew" => "现有版本高于发布清单的兼容范围，已保留当前安装。",
            "updatePermission" => "系统更新器需要更高权限。请在系统中授权后重试。",
            "updateBusy" => "系统报告文件被占用或另一项安装正在进行。释放占用后可重试。",
            "updateRestart" => "系统更新器要求重新启动设备。重启后可继续验证。",
            "updateTimeout" => "等待原渠道更新器超时。重试时将重新检查实际版本。",
            "updaterBlocked" => {
                "原渠道更新器未完成操作，请检查系统授权或关闭占用中的客户端后重试。"
            }
            "runtimeMissing" | "updateUnavailable" => "未找到该安装渠道支持的更新工具。",
            "upgradeIncomplete" | "instanceChanged" => "原客户端入口或版本已变化，请重新检测。",
            "terminalEntry" => "客户端已安装，但终端入口尚未配置。请重试。",
            "npmEntryMissing" => {
                "已找到原有 npm 全局安装，但对应的命令入口缺失。请修复该安装的 npm 命令链接后重试。"
            }
            "clientBusy" => "另一个准备任务正在更新该客户端，稍后可重试。",
            "managedRecovery" => "应用管理目录内有待恢复的升级，请重试。",
            "desktopAdapterMissing" => "此桌面产品缺少配置或连接验证适配。",
            "diskFull" => "磁盘可用空间不足，请释放空间后重试。",
            "artifactWrite" => "无法写入安装文件，请检查目录权限后重试。",
            "digestMismatch" => "安装包校验失败，请重试。",
            "network" | "artifactHttp" => "下载失败，请检查网络后重试。",
            "installedModified" => "受管理的安装文件校验失败。",
            "archive" | "archiveTool" => "安装包解压失败，请检查发布制品。",
            "versionMismatch" => "安装包的版本与发布记录不一致。",
            "geminiKeyGroup" => "当前 Key 分组不支持 Gemini 原生接口，发布清单没有可用的备用协议。",
            "geminiRecoveryFailed" => {
                "Gemini 原生接口和本次尝试的备用连接均未通过验证，可重试或更换 Key。"
            }
            "probeAuth" => "网关拒绝了这把 Key，请更换有效的 Token Matrix Key。",
            "probePermission" => "这把 Key 缺少客户端调用权限，请检查平台授权。",
            "probeQuota" => "这把 Key 的可用额度不足，请补充额度后重试。",
            "probeModel" => "网关暂时无法提供已尝试的模型，请稍后重试。",
            "probeTransient" => "模型服务暂时无法连接，请稍后重试。",
            "probeRequest" => "安装助手已尝试其他配置，网关仍未接受连接。",
            "geminiWorkspaceTrust" => "客户端未接受临时验证目录，请重试。",
            "probeResponse" | "clientExit" | "probeTimeout" if state.installed => {
                "安装助手已尝试修复，客户端仍未能连接。"
            }
            "skillStep" | "skillIncomplete" => "安装助手未完成当前平台的安装步骤，请重试。",
            _ => "当前安装步骤未完成，请重试。",
        }
    }
    pub async fn cancellation(&self) {
        let _ = self.cancel_signal.subscribe().wait_for(|v| *v).await;
    }
    pub async fn cancel(&self) {
        let worker = self.worker.lock().unwrap().take();
        if let Some(handle) = worker {
            if !handle.is_finished() {
                self.cancel_signal.send_replace(true);
            }
            let _ = handle.await;
        }
        let mut state = self.state.lock().unwrap();
        if state.status == "running" {
            state.status = "cancelled";
            state.can_retry = true;
            state.message = "任务已取消。";
        }
    }

    pub fn progress(
        &self,
        phase: &str,
        preparation: Option<&str>,
        bytes: Option<u64>,
        total: Option<u64>,
    ) {
        let (phase, message) = match phase {
            "detect" => ("detect", "正在检查设备。"),
            "download" => ("download", "正在下载并校验安装包。"),
            "upgrade" => ("upgrade", "正在通过原渠道升级客户端。"),
            "install" => ("install", "正在安装客户端。"),
            "configure" => ("configure", "正在配置客户端连接。"),
            "verify" => ("verify", "正在验证客户端连接。"),
            _ => return,
        };
        let mut s = self.state.lock().unwrap();
        if s.status != "running" {
            return;
        }
        if s.phase != phase {
            self.log.write(
                "INFO",
                "skill.action",
                format_args!("{} 执行 {phase}", self.platform),
            );
        }
        s.phase = phase;
        s.message = message;
        if let Some(value) = preparation {
            s.preparation = match value {
                "install" => Some("install"),
                "upgrade" => Some("upgrade"),
                "reuse" => Some("reuse"),
                _ => s.preparation,
            };
        }
        s.downloaded = bytes;
        s.total = total;
        if phase == "download" {
            s.needs_artifacts = Some(true);
        }
        if phase == "configure" || phase == "verify" {
            s.installed = true;
        }
    }

    pub fn retrying_protocol(&self, protocol: &str) {
        let mut state = self.state.lock().unwrap();
        if state.status == "running" {
            state.message = match protocol {
                "openai-responses" => "正在自动切换到 Responses 接口并重新验证。",
                "openai-completions" => "正在自动切换到 Chat Completions 接口并重新验证。",
                _ => "正在尝试原生接口并重新验证。",
            };
        }
    }
    pub fn ready(&self, entry: VerifiedEntry) {
        *self.entry.lock().unwrap() = Some(entry);
        let mut s = self.state.lock().unwrap();
        s.status = "ready";
        s.phase = "verify";
        s.installed = true;
        s.message = "客户端已安装并通过连接验证。";
    }

    pub async fn launch(&self, directory: Option<&std::path::Path>) -> Result<()> {
        let entry = self.entry.lock().unwrap().clone().ok_or("launch")?;
        entry
            .check_connection(&self.binary, self.workspace.path())
            .await?;
        entry.open(directory, self.workspace.path())
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        if let Some(handle) = self.worker.get_mut().unwrap().take() {
            handle.abort();
        }
    }
}
