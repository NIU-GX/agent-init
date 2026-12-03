use super::{
    Diagnostics, Result,
    install::{Inspection, Installation},
    pi,
};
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
    message: &'static str,
    installed: bool,
    can_retry: bool,
}

#[derive(Default, serde::Serialize)]
pub struct Checkpoint {
    artifacts: bool,
    installed: bool,
    configured: bool,
}

impl Checkpoint {
    fn observe(&mut self, facts: &Inspection) {
        self.artifacts =
            !facts.verified_artifacts.is_empty() && facts.verified_artifacts.iter().all(|v| *v);
        self.installed = facts.verified_installation == Some(true);
        self.configured &= self.installed;
    }

    pub fn allowed(&self) -> Vec<&'static str> {
        let mut actions = vec!["inspect", "detect", "download"];
        if self.artifacts || self.installed {
            actions.push("install");
        }
        if self.installed {
            actions.push("configure");
        }
        if self.configured && self.installed {
            actions.push("verify");
        }
        actions
    }

    pub fn prerequisite(&self) -> &'static str {
        if self.configured {
            "verify"
        } else if self.installed {
            "configure"
        } else if self.artifacts {
            "install"
        } else {
            "download"
        }
    }
}

pub struct Job {
    pub id: String,
    pub install: Installation,
    pub workspace: tempfile::TempDir,
    pub model: String,
    pub binary: PathBuf,
    pub instructions: String,
    pub candidates: Vec<Value>,
    pub log: Arc<Diagnostics>,
    state: Mutex<Snapshot>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl Job {
    pub fn new(
        install: Installation,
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
                message: "正在读取平台安装步骤。",
                installed: false,
                can_retry: false,
            }),
            id,
            install,
            workspace,
            model,
            binary,
            instructions,
            candidates,
            log,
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
            state.message = "正在检查安装目标。";
            state.can_retry = false;
        }
        *worker = Some(tokio::spawn(async move {
            let result = tokio::time::timeout(
                std::time::Duration::from_secs(1800),
                pi::run_skill(&job, &key),
            )
            .await
            .unwrap_or(Err("skillTimeout"));
            let mut state = job.state.lock().unwrap();
            if state.status != "running" {
                return;
            }
            if let Err(code) = result {
                job.log.write(
                    "WARN",
                    "skill.result",
                    format_args!("步骤={}，原因={code}", state.phase),
                );
                state.status = "failed";
                state.can_retry = !matches!(code, "geminiKeyGroup" | "probeAuth");
                state.message = match code {
                    "digestMismatch" => "安装包校验失败，请重试。",
                    "network" | "artifactHttp" => "下载失败，请检查网络后重试。",
                    "installedModified" => "受管理的安装文件校验失败。",
                    "archive" | "archiveTool" => "安装包解压失败，请检查发布制品。",
                    "versionMismatch" => "安装包的版本与发布记录不一致。",
                    "geminiKeyGroup" => "当前可用的连接方式未能接通 Gemini。",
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
        }));
    }
    pub async fn cancel(&self) {
        let worker = self.worker.lock().unwrap().take();
        if let Some(handle) = worker {
            handle.abort();
            let _ = handle.await;
        }
        let mut state = self.state.lock().unwrap();
        if state.status == "running" {
            state.status = "cancelled";
            state.can_retry = true;
            state.message = "任务已取消。";
        }
    }

    pub fn inspect(&self, checkpoint: &mut Checkpoint) -> Inspection {
        let facts = self.install.inspect();
        checkpoint.observe(&facts);
        self.state.lock().unwrap().installed = checkpoint.installed;
        facts
    }

    pub async fn action(
        &self,
        action: &str,
        checkpoint: &mut Checkpoint,
        key: &str,
    ) -> Result<&'static str> {
        if self.status() != "running" {
            return Err("cancelled");
        }
        if !checkpoint.allowed().contains(&action) {
            return Err("prerequisiteMissing");
        }
        let (phase, message) = match action {
            "detect" => ("detect", "正在检查设备。"),
            "download" => ("download", "正在下载并校验安装包。"),
            "install" => ("install", "正在安装客户端。"),
            "configure" => ("configure", "正在配置连接。"),
            "verify" => ("verify", "正在验证客户端连接。"),
            _ => return Err("unknownAction"),
        };
        {
            let mut s = self.state.lock().unwrap();
            s.phase = phase;
            s.message = message;
        }
        self.log.write(
            "INFO",
            "skill.action",
            format_args!("{} 执行 {phase}", self.install.platform),
        );
        let mut result = "ok";
        match phase {
            "detect" => {
                checkpoint.installed = self.install.detected()?;
                checkpoint.configured &= checkpoint.installed;
                if checkpoint.installed {
                    result = "reused";
                }
            }
            "download" => {
                self.install.download(&self.log).await?;
                checkpoint.artifacts = true;
            }
            "install" => {
                self.install.install(&self.log).await?;
                checkpoint.installed = true;
            }
            "configure" => {
                checkpoint.configured = false;
                self.install.configure()?;
                checkpoint.configured = true;
            }
            "verify" => self.install.verify(key, &self.log).await?,
            _ => unreachable!(),
        }
        let mut state = self.state.lock().unwrap();
        if state.status != "running" {
            return Err("cancelled");
        }
        state.installed = checkpoint.installed;
        if phase == "verify" {
            state.status = "ready";
            state.message = "客户端已安装并通过连接验证。";
            state.can_retry = false;
        }
        self.log.write(
            "INFO",
            "skill.action",
            format_args!("{} {phase} 完成，结果={result}", self.install.platform),
        );
        Ok(result)
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        if let Some(handle) = self.worker.get_mut().unwrap().take() {
            handle.abort();
        }
    }
}
