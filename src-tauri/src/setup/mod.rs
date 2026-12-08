mod catalog;
#[cfg(test)]
mod credential;
mod diagnostics;
mod feedback;
mod http;
mod installed;
mod launch;
mod models;
mod pi;
mod skill_state;
mod task;

// 历史安装布局与用户配置的回归夹具，仅在测试构建中编译。
#[cfg(test)]
mod artifacts;
#[cfg(test)]
mod desktop;
#[cfg(test)]
mod discovery;
#[cfg(test)]
mod install;
#[cfg(test)]
mod install_test;
#[cfg(test)]
mod lifecycle_test;
#[cfg(test)]
#[path = "../tools/terminal.rs"]
mod terminal;

use diagnostics::Diagnostics;
use reqwest::Client;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::{collections::HashMap, sync::Arc};
use tokio::sync::Mutex;
use zeroize::Zeroizing;

type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone)]
struct RegisteredJob {
    job: Arc<task::Job>,
    family: String,
    // 并发重试可能仍携带刚被替换的任务 ID。
    retry_of: Option<String>,
}

impl std::ops::Deref for RegisteredJob {
    type Target = task::Job;

    fn deref(&self) -> &Self::Target {
        &self.job
    }
}

pub struct Setup {
    log: Arc<Diagnostics>,
    jobs: Mutex<HashMap<String, RegisteredJob>>,
    client: Client,
    root: PathBuf,
    pi_binary: PathBuf,
    credential_change: Mutex<()>,
}

impl Setup {
    pub fn new(data: PathBuf, resources: PathBuf) -> std::result::Result<Self, reqwest::Error> {
        let log = Diagnostics::new(&data);
        log.write(
            "INFO",
            "startup",
            format_args!(
                "启动安装助手 {} {} {}",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                std::env::consts::ARCH
            ),
        );
        // 旧账号只使用这一条应用专属凭据。清理失败时仍可使用新密钥入口。
        if let Ok(entry) = keyring::Entry::new(
            "com.agentinit.app.account.token-matrix.com",
            "refresh-token",
        ) {
            if !matches!(
                entry.delete_credential(),
                Ok(()) | Err(keyring::Error::NoEntry)
            ) {
                log.write(
                    "WARN",
                    "credentials.migration",
                    format_args!("旧账号凭据清理失败"),
                );
            }
        }
        let builder = http::client_builder().https_only(true);
        #[cfg(feature = "desktop-e2e")]
        let builder = if let Some(path) = std::env::var_os("DESKTOP_TEST_CA") {
            let pem = std::fs::read(path).expect("读取 CI 的一次性 CA");
            builder.add_root_certificate(reqwest::Certificate::from_pem(&pem)?)
        } else {
            builder
        };
        let client = builder.build()?;
        Ok(Self {
            log: Arc::new(log),
            jobs: Mutex::new(HashMap::new()),
            client,
            root: data.join("setup"),
            pi_binary: pi::binary_path(&resources),
            credential_change: Mutex::new(()),
        })
    }

    async fn resolve_skill(
        &self,
        group: &models::ModelFamily,
        key: &str,
    ) -> Result<(
        &'static catalog::Client,
        catalog::ResolvedSkill,
        &'static str,
    )> {
        let (source, result) = if cfg!(any(all(dev, debug_assertions), feature = "local-skills")) {
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../skills");
            (
                "local",
                catalog::local::local_client(&root, group, &self.log),
            )
        } else {
            let endpoint = catalog::endpoint(&group.family).ok_or("unavailable")?;
            let remote =
                catalog::read_skill(&self.log, endpoint, self.client.get(endpoint), key).await;
            (
                "remote",
                remote.and_then(|bundle| catalog::select_remote(bundle, group)),
            )
        };
        let (client, skill) = result.inspect_err(|why| {
            self.log.write(
                "WARN",
                "skill.source",
                format_args!("{} 来源={source}，读取失败（{why}）", group.family),
            );
        })?;
        self.log.write(
            "INFO",
            "skill.source",
            format_args!("{}/{} 已选择 Skill，来源={source}", group.family, client.id),
        );
        Ok((client, skill, source))
    }

    async fn list_families(&self, families: &[models::ModelFamily], key: &str) -> Result<Value> {
        // 每个家族最多读取一次，权限清单中没有的家族不会收到请求。
        let read = |family: &'static str| async move {
            if let Some(group) = families.iter().find(|c| c.family == family) {
                Some(self.resolve_skill(group, key).await)
            } else {
                None
            }
        };
        let (gpt, claude, gemini) = tokio::join!(read("gpt"), read("claude"), read("gemini"));
        let mut bundles: HashMap<_, _> = [("gpt", gpt), ("claude", claude), ("gemini", gemini)]
            .into_iter()
            .filter_map(|(family, result)| result.map(|r| (family, r)))
            .collect();
        let mut message = None;
        let mut platforms = Vec::with_capacity(families.len());
        for group in families {
            let result = bundles
                .remove(group.family.as_str())
                .unwrap_or(Err("unknownTool"));
            match result {
                Err("invalidKey") => return Err("invalidKey"),
                Err("unavailable" | "unknownTool" | "withdrawnSkill") | Ok(_) => (),
                Err(_) => message = Some("部分平台的安装信息暂不可用，可稍后重试。"),
            }
            let reason = result.as_ref().err().copied().map(|code| match code {
                "unknownTool" => "当前版本尚未适配此工具或平台。",
                "withdrawnSkill" => "安装服务已撤回此平台的 Skill（HTTP 410）。",
                "missingSkill" => "安装服务尚未发布此平台的 Skill（HTTP 404）。",
                "localSkillMissing" => "开发目录缺少此工具的本地 Skill。",
                "localSkillUnavailable" => {
                    "本地 Skill 尚未提供此工具在当前系统与架构上的安装方案。"
                }
                "localSkillInvalid" => "本地 Skill 的内容有误。",
                "unavailable" => "Skill 暂无同时匹配本机和当前模型权限的安装目标。",
                "skillPermission" => "当前密钥没有读取此平台 Skill 的权限。",
                "rateLimited" => "Skill 服务请求过于频繁，请稍后重试。",
                "network" => "无法读取远程 Skill，请检查网络后重试。",
                "piGateway" => "Skill 指定的客户端连接地址不属于当前网关。",
                _ => "远程 Skill 格式有误，请检查服务端发布内容。",
            });
            let (client, kind, source) = match result {
                Ok((client, skill, source)) => {
                    (Some(client), Some(skill.target.kind), Some(source))
                }
                Err(_) => (None, None, None),
            };
            // 只有一个兼容客户端时，即使 Skill 暂不可用也能查看任务和移除原有密钥。
            let id = client
                .or_else(|| {
                    let mut known = catalog::CLIENTS.iter().filter(|c| c.compatible(group));
                    let first = known.next()?;
                    known.next().is_none().then_some(first)
                })
                .map_or("", |c| c.id);
            platforms.push(json!({
                "id": id, "name": client.map_or(group.family_name.as_str(), |c| c.tool),
                "tool": client.map_or("", |c| c.tool),
                "family": group.family, "familyName": group.family_name,
                "kind": kind, "available": client.is_some(), "unavailableReason": reason, "skillSource": source,
            }));
        }
        Ok(json!({ "platforms":platforms, "message":message, "canRetry":message.is_some() }))
    }

    fn local_platforms(&self, key_hash: Option<&str>) -> Result<Vec<Value>> {
        let mut rows = Vec::new();
        for client in catalog::CLIENTS {
            let record = installed::Installed::load(&self.root, client.id);
            let unreadable = record.is_err();
            let record = record.ok().flatten();
            let can_restore = has_backup(&self.root, client.id)?;
            if record.is_none() && !can_restore && !unreadable {
                continue;
            }
            let family = record
                .as_ref()
                .map_or(default_family(client.id), |r| &r.family);
            rows.push(json!({"id":client.id,"name":client.tool,"tool":client.tool,
                "family":family,"familyName":family,"available":false,"canRestore":can_restore,
                "kind":record.as_ref().map(|r| &r.context["target"]["kind"]),
                "recordUnreadable":unreadable,"remembered":record.as_ref().is_some_and(|r| Some(r.key_hash.as_str()) == key_hash)}));
        }
        Ok(rows)
    }

    async fn connect(&self, supplied: Option<Zeroizing<String>>) -> Result<Value> {
        let _guard = self.credential_change.lock().await;
        let previous = load_connection()?;
        let legacy = if supplied.is_none() && previous.is_none() {
            legacy_connection()?
        } else {
            None
        };
        let Some(key) = supplied.as_ref().or(previous.as_ref()).or(legacy.as_ref()) else {
            let platforms = self.local_platforms(None)?;
            return Ok(if platforms.is_empty() {
                Value::Null
            } else {
                json!({"platforms":platforms,"message":"未连接密钥，可以使用本机保存的恢复记录。","canRetry":true})
            });
        };
        if key.is_empty() || key.len() > 4096 || !key.bytes().all(|c| c.is_ascii_graphic()) {
            return Err("invalidKey");
        }
        let changed = previous.as_ref() != Some(key);
        if changed
            && self
                .jobs
                .lock()
                .await
                .values()
                .any(|job| job.status() == "running")
        {
            return Err("connectionBusy");
        }
        let key_hash = installed::key_hash(key);
        let mut catalog = match models::discover(&self.pi_binary, key, &self.log).await {
            Ok(authorized) => self.list_families(&authorized.platforms, key).await?,
            Err(code)
                if supplied.is_none() && (code == "network" || inference_unavailable(code)) =>
            {
                let platforms = self.local_platforms(Some(&key_hash))?;
                if platforms.is_empty() {
                    return Err(code);
                }
                json!({"platforms":platforms,"message":"暂时无法读取在线目录，可管理本机保存的恢复记录。","canRetry":true})
            }
            Err(code) => return Err(code),
        };
        if let Some(platforms) = catalog["platforms"].as_array_mut() {
            for row in platforms.iter_mut() {
                let Some(id) = row["id"].as_str().filter(|id| !id.is_empty()) else {
                    continue;
                };
                let record = installed::Installed::load(&self.root, id);
                let unreadable = record.is_err();
                let remembered = record.ok().flatten().is_some_and(|r| {
                    r.key_hash == key_hash
                        && row["family"].as_str() == Some(&r.family)
                        && r.matches_kind(row["kind"].as_str())
                });
                let can_restore = has_backup(&self.root, id)?;
                row["remembered"] = json!(remembered);
                row["recordUnreadable"] = json!(unreadable);
                row["canRestore"] = json!(can_restore);
            }
            for local in self.local_platforms(Some(&key_hash))? {
                if local["canRestore"] == true && !platforms.iter().any(|p| p["id"] == local["id"])
                {
                    platforms.push(local);
                }
            }
        }
        if changed {
            connection_entry()?
                .set_password(key)
                .map_err(|_| "storage")?;
            self.jobs.lock().await.clear();
            self.log.clear_all_models();
        }
        Ok(catalog)
    }

    // 调用方在查找任务、准备 Skill 和发布新任务期间持有 credential_change。
    async fn start_locked(
        &self,
        platform: &str,
        family: &str,
        kind: Option<&str>,
        retry_of: Option<&str>,
    ) -> Result<Value> {
        if let Some(job) = self
            .jobs
            .lock()
            .await
            .get(platform)
            .filter(|j| j.status() == "running")
        {
            return if job.family == family && kind.is_none_or(|k| k == job.target.kind) {
                Ok(job.snapshot())
            } else {
                Err("clientBusy")
            };
        }
        if !catalog::valid_id(platform) || catalog::endpoint(family).is_none() {
            return Err("unavailable");
        }
        self.log.clear_models(platform, family);
        self.log
            .write("INFO", "setup.start", format_args!("开始准备 {platform}"));
        let credential = load_connection()?.ok_or("invalidKey")?;
        let expected = catalog::CLIENTS
            .iter()
            .find(|c| c.id == platform)
            .ok_or("unavailable")?;
        let mut models = models::bootstrap(
            &self.pi_binary,
            expected.tool,
            family,
            &credential,
            &self.log,
        )
        .await?;
        let (client, skill, source) = self.resolve_skill(&models.group, &credential).await?;
        if client.id != platform || kind.is_some_and(|expected| expected != skill.target.kind) {
            return Err("skillChanged");
        }
        let (minimum, maximum) = skill.target.bounds()?;
        self.log.write(
            "INFO",
            "setup.target",
            format_args!(
                "{platform} 来源={source}，目标版本={}，最低版本={minimum}，最高版本={}",
                skill.target.version,
                maximum.map_or_else(|| "不限".into(), |v| v.to_string())
            ),
        );
        // 仅按同一密钥已验收的记录调整本次目录的顺序。旧记录缺失时沿用目录顺序。
        if let Ok(Some(record)) = installed::Installed::load(&self.root, platform)
            && record.family == family
            && record.key_hash == installed::key_hash(&credential)
        {
            models.prefer_verified_startup(&record.context["piProvider"]);
        }
        let mut startup = models.startup.iter();
        let mut last_failure = None;
        let (pi_model, workspace) = loop {
            let selected = startup.next().ok_or(last_failure.unwrap_or("noPiModel"))?;
            let model = models::PiModel {
                pi: &selected.model,
                pi_api: &selected.api,
            };
            self.log
                .record_models(platform, family, model.pi, None, &credential);
            self.log.write(
                "INFO",
                "models.pi",
                format_args!(
                    "Pi 启动模型={}，协议={}，协议来源={}",
                    models::diagnostic_name(model.pi, &credential),
                    model.pi_api,
                    selected.source
                ),
            );
            match pi::choose_client_model(
                &self.pi_binary,
                &skill,
                &model,
                &models,
                &credential,
                &self.log,
            )
            .await
            {
                Ok(workspace) => break (model, workspace),
                Err(code @ ("piInference" | "piInferenceTimeout" | "piChoice"))
                    if startup.len() > 0 =>
                {
                    last_failure = Some(code);
                    self.log.write(
                        "WARN",
                        "models.pi",
                        format_args!(
                            "本次启动候选未完成推理，原因={code}，重新选择尚未尝试的授权模型"
                        ),
                    );
                }
                Err(code) => return Err(code),
            }
        };
        let root = self.root.clone();
        self.log
            .write("INFO", "credentials.save", format_args!("写入系统密钥库"));
        key_entry(platform)?
            .set_password(&credential)
            .map_err(|_| "storage")?;
        self.log.write(
            "INFO",
            "credentials.save",
            format_args!("已保存到系统密钥库"),
        );
        let job = task::Job::new(
            platform.into(),
            skill.target,
            root,
            workspace,
            pi_model.pi.into(),
            self.pi_binary.clone(),
            skill.bundle.instructions,
            models.candidates,
            self.log.clone(),
        );
        self.jobs.lock().await.insert(
            platform.into(),
            RegisteredJob {
                job: job.clone(),
                family: family.into(),
                retry_of: retry_of.map(str::to_owned),
            },
        );
        job.start(credential);
        Ok(job.snapshot())
    }

    async fn migrate_legacy(&self, platform: &str, key: &str) -> Result<()> {
        let client = catalog::CLIENTS
            .iter()
            .find(|c| c.id == platform)
            .ok_or("unavailable")?;
        let record = installed::Installed::load(&self.root, platform)?;
        let family = record
            .as_ref()
            .map_or(default_family(platform), |r| r.family.as_str());
        let models =
            models::bootstrap(&self.pi_binary, client.tool, family, key, &self.log).await?;
        let (resolved, skill, _) = self.resolve_skill(&models.group, key).await?;
        if resolved.id != platform {
            return Err("skillChanged");
        }
        let pi = models.startup.first().ok_or("noPiModel")?;
        let base = match pi.api.as_str() {
            "openai-completions" | "openai-responses" => "https://token-matrix.com/v1",
            "anthropic-messages" | "google-generative-ai" => "https://token-matrix.com",
            _ => return Err("piProtocol"),
        };
        let mut context = json!({"platform":platform,"root":self.root,"target":skill.target,"candidates":models.candidates,
            "legacy":true,"installedRecord":installed::path(&self.root,platform)?,"piModel":pi.model,
            "piProvider":{"model":pi.model,"baseUrl":base,"api":pi.api},"piProtocol":pi.api});
        if let Some(record) = record {
            context["target"] = record.context["target"].clone();
            let binding = &record.context["binding"];
            context["binding"] = json!({"model":binding["model"],"baseUrl":binding["baseUrl"],"protocol":binding["protocol"]});
        }
        skill_state::migrate(&self.root, platform, &skill.bundle.instructions, context)
    }

    async fn manage(
        &self,
        platform: &str,
        operation: &str,
        key: Option<&str>,
    ) -> Result<()> {
        if !skill_state::exists(&self.root, platform)? {
            if !has_backup(&self.root, platform)?
                && installed::Installed::load(&self.root, platform)?.is_none()
            {
                return Ok(());
            }
            self.migrate_legacy(platform, key.ok_or("legacyRecoveryRequiresKey")?)
                .await?;
        }
        if let Some(key) = key {
            skill_state::prepare_online(&self.root, platform)?;
            match pi::manage(
                &self.pi_binary,
                &self.root,
                platform,
                operation,
                key,
                &self.log,
            )
            .await
            {
                Err(code) if inference_unavailable(code) => {
                    self.log.write(
                        "WARN",
                        "setup.recovery",
                        format_args!("{platform} Pi 无法推理（{code}），检查离线恢复命令"),
                    );
                }
                Ok(()) if operation == "remove" => {
                    return skill_state::finish_remove(&self.root, platform);
                }
                result => return result,
            }
        }
        skill_state::replay(&self.root, platform, operation).await
    }

    async fn retry(&self, task_id: &str) -> Result<Value> {
        let _guard = self.credential_change.lock().await;
        let job = self
            .jobs
            .lock()
            .await
            .values()
            .find(|job| job.id == task_id || job.retry_of.as_deref() == Some(task_id))
            .cloned()
            .ok_or("unavailable")?;
        if job.id != task_id || !matches!(job.status(), "failed" | "cancelled") {
            return Ok(job.snapshot());
        }
        self.start_locked(
            &job.platform,
            &job.family,
            Some(&job.target.kind),
            Some(task_id),
        )
        .await
    }

    async fn job(&self, id: &str) -> Result<Arc<task::Job>> {
        self.jobs
            .lock()
            .await
            .values()
            .find(|j| j.id == id)
            .map(|entry| entry.job.clone())
            .ok_or("unavailable")
    }
}

fn job_family(job: &task::Job) -> Option<&str> {
    job.candidates.first()?.get("family")?.as_str()
}

fn inference_unavailable(code: &str) -> bool {
    matches!(
        code,
        "invalidKey"
            | "piInference"
            | "piInferenceTimeout"
            | "noPiModel"
            | "rateLimited"
            | "probeQuota"
            | "probeAuth"
            | "piStart"
            | "piTimeout"
    )
}

fn default_family(platform: &str) -> &'static str {
    match platform {
        "codex" => "gpt",
        "antigravity" => "gemini",
        "claude" => "claude",
        _ => "",
    }
}

fn has_backup(root: &std::path::Path, platform: &str) -> Result<bool> {
    if skill_state::exists(root, platform)? {
        return Ok(true);
    }
    let mut names = vec![
        format!("connection-{platform}.saved"),
        format!("connection-{platform}.pending"),
    ];
    if platform == "antigravity" {
        names.push("antigravity-gateway-binding.json".into());
    }
    for name in names {
        if root.join(name).try_exists().map_err(|_| "recordStorage")? {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(crate) fn client_key_entry(platform: &str) -> Result<keyring::Entry> {
    if !catalog::valid_id(platform) {
        return Err("invalidKey");
    }
    keyring::Entry::new("com.agentinit.app.client.token-matrix.com", platform)
        .map_err(|_| "storage")
}

fn key_entry(platform: &str) -> Result<keyring::Entry> {
    if !catalog::valid_id(platform) {
        return Err("unavailable");
    }
    keyring::Entry::new("com.agentinit.app.setup.token-matrix.com", platform).map_err(|_| "storage")
}

fn connection_entry() -> Result<keyring::Entry> {
    keyring::Entry::new("com.agentinit.app.connection.token-matrix.com", "api-key")
        .map_err(|_| "storage")
}

fn load_connection() -> Result<Option<Zeroizing<String>>> {
    read_entry(connection_entry()?)
}

// 旧版按平台保存向导密钥。只有各平台使用同一把密钥时才可自动复验并迁移。
fn legacy_connection() -> Result<Option<Zeroizing<String>>> {
    let mut found = None;
    for platform in ["codex", "claude", "gemini"] {
        if let Some(value) = read_entry(key_entry(platform)?)? {
            if found.as_ref().is_some_and(|previous| previous != &value) {
                return Ok(None);
            }
            found = Some(value);
        }
    }
    Ok(found)
}

fn read_entry(entry: keyring::Entry) -> Result<Option<Zeroizing<String>>> {
    match entry.get_password() {
        Ok(value) => Ok(Some(Zeroizing::new(value))),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err("storage"),
    }
}

#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Action {
    LogPath,
    SendFeedback {
        platform: Option<String>,
        family: Option<String>,
        categories: Vec<String>,
        description: String,
        stage: feedback::Stage,
        elapsed_seconds: Option<u64>,
    },
    ChooseDirectory,
    Connect {
        key: Option<String>,
    },
    HasKey {
        platform: String,
    },
    Task {
        platform: String,
        family: String,
        kind: Option<String>,
    },
    Start {
        platform: String,
        family: String,
        kind: Option<String>,
    },
    RemoveKey {
        platform: String,
    },
    RestoreConfig {
        platform: String,
    },
    ForgetInstallation {
        platform: String,
    },
    Snapshot {
        task_id: String,
    },
    Cancel {
        task_id: String,
    },
    Retry {
        task_id: String,
    },
    Launch {
        task_id: String,
        directory: Option<PathBuf>,
    },
}

#[tauri::command]
pub async fn setup_execute(
    window: tauri::WebviewWindow,
    setup: tauri::State<'_, Setup>,
    action: Action,
) -> Result<Value> {
    if window.label() != "main" {
        return Err("unavailable");
    }
    match action {
        Action::LogPath => Ok(json!(setup.log.file)),
        Action::SendFeedback {
            platform,
            family,
            categories,
            description,
            stage,
            elapsed_seconds,
        } => {
            feedback::send(
                &setup,
                platform,
                family,
                categories,
                description,
                stage,
                elapsed_seconds,
            )
            .await
        }
        Action::ChooseDirectory => {
            use tauri_plugin_dialog::DialogExt;
            let (send, receive) = tokio::sync::oneshot::channel();
            window.dialog().file().pick_folder(move |path| {
                let _ = send.send(path.and_then(|p| p.into_path().ok()));
            });
            Ok(json!(receive.await.map_err(|_| "launch")?))
        }
        Action::Connect { key } => setup.connect(key.map(Zeroizing::new)).await,
        Action::HasKey { platform } => {
            let _guard = setup.credential_change.lock().await;
            let saved = read_entry(key_entry(&platform)?)
                .inspect_err(|code| {
                    setup.log.write(
                        "WARN",
                        "credentials.read",
                        format_args!("读取本机凭据失败：{code}"),
                    )
                })?
                .is_some();
            Ok(json!(saved))
        }
        Action::Task {
            platform,
            family,
            kind,
        } if catalog::valid_id(&platform) => {
            let _guard = setup.credential_change.lock().await;
            if let Some(job) = setup.jobs.lock().await.get(&platform) {
                return Ok(
                    if job.family == family && kind.as_deref().is_none_or(|k| k == job.target.kind)
                    {
                        job.snapshot()
                    } else {
                        Value::Null
                    },
                );
            }
            let record = installed::Installed::load(&setup.root, &platform)?;
            Ok(match record {
                Some(r)
                    if r.family == family
                        && r.matches_kind(kind.as_deref())
                        && load_connection()?
                            .is_some_and(|k| installed::key_hash(&k) == r.key_hash) =>
                {
                    r.snapshot(&platform)
                }
                _ => Value::Null,
            })
        }
        Action::Task { .. } => Err("unavailable"),
        Action::Snapshot { task_id } => Ok(setup.job(&task_id).await?.snapshot()),
        Action::Cancel { task_id } => {
            let _guard = setup.credential_change.lock().await;
            let job = setup.job(&task_id).await?;
            if job.status() == "running" {
                job.cancel().await;
            }
            Ok(job.snapshot())
        }
        Action::Retry { task_id } => setup.retry(&task_id).await,
        Action::Launch { task_id, directory } => {
            let _guard = setup.credential_change.lock().await;
            let platform = if let Some(id) = task_id.strip_prefix("installed:") {
                id.to_owned()
            } else {
                let job = setup.job(&task_id).await?;
                if job.status() != "ready" {
                    return Err("launch");
                }
                job.platform.clone()
            };
            let _lock = client_lock(&setup.root, &platform)?;
            let record = installed::Installed::load(&setup.root, &platform)?.ok_or("launch")?;
            let key = load_connection()?.ok_or("invalidKey")?;
            if installed::key_hash(&key) != record.key_hash {
                return Err("invalidKey");
            }
            skill_state::check_launch(&setup.root, &platform)?;
            tokio::task::spawn_blocking(move || {
                let _lock = _lock;
                launch::open(&platform, &record.entry, directory)
            })
            .await
            .map_err(|_| "launch")??;
            Ok(Value::Null)
        }
        Action::Start {
            platform,
            family,
            kind,
        } => {
            let _guard = setup.credential_change.lock().await;
            setup
                .start_locked(&platform, &family, kind.as_deref(), None)
                .await
                .inspect_err(|code| {
                    setup
                        .log
                        .write("WARN", "setup.result", format_args!("准备结束：{code}"))
                })
        }
        Action::ForgetInstallation { platform } => {
            let _guard = setup.credential_change.lock().await;
            if setup
                .jobs
                .lock()
                .await
                .get(&platform)
                .is_some_and(|job| job.status() == "running")
            {
                return Err("clientBusy");
            }
            let _lock = client_lock(&setup.root, &platform)?;
            installed::forget(&setup.root, &platform)?;
            setup.jobs.lock().await.remove(&platform);
            Ok(Value::Null)
        }
        Action::RemoveKey { ref platform } | Action::RestoreConfig { ref platform } => {
            let restore = matches!(action, Action::RestoreConfig { .. });
            let _guard = setup.credential_change.lock().await;
            let existing = setup.jobs.lock().await.get(platform).cloned();
            if let Some(job) = &existing {
                job.cancel().await;
            }
            let root = &setup.root;
            let _lock = client_lock(root, platform)?;
            let key = load_connection()?;
            setup
                .manage(
                    platform,
                    if restore { "restore" } else { "remove" },
                    key.as_ref().map(|key| key.as_str()),
                )
                .await?;
            match client_key_entry(platform)?.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => (),
                Err(_) => return Err("storage"),
            }
            match key_entry(platform)?.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => {
                    installed::forget(root, platform)?;
                    if restore {
                        skill_state::forget_recovery(root, platform)?;
                    }
                    setup.jobs.lock().await.remove(platform);
                    setup.log.write(
                        "INFO",
                        "credentials.remove",
                        format_args!("本机密钥已移除或不存在"),
                    );
                    Ok(Value::Null)
                }
                Err(_) => {
                    setup.log.write(
                        "WARN",
                        "credentials.remove",
                        format_args!("无法从系统密钥库移除密钥"),
                    );
                    Err("storage")
                }
            }
        }
    }
}

pub(super) fn client_lock(root: &std::path::Path, platform: &str) -> Result<std::fs::File> {
    if !catalog::CLIENTS.iter().any(|c| c.id == platform) {
        return Err("unavailable");
    }
    std::fs::create_dir_all(root).map_err(|_| "storage")?;
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(format!(".pi-{platform}.lock")))
        .map_err(|_| "storage")?;
    lock.try_lock().map_err(|_| "clientBusy")?;
    Ok(lock)
}

#[cfg(test)]
mod source_tests {
    use super::*;

    #[tokio::test]
    async fn duplicate_retry_returns_the_replacement_even_if_it_already_failed() {
        let dir = tempfile::tempdir().unwrap();
        let setup = Setup {
            log: Arc::new(Diagnostics::new(dir.path())),
            jobs: Mutex::default(),
            client: Client::new(),
            root: dir.path().into(),
            pi_binary: PathBuf::new(),
            credential_change: Mutex::new(()),
        };
        let skills = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../skills");
        let skill =
            catalog::local::target(&skills, "antigravity", "antigravity-cli", "cli").unwrap();
        let job = task::Job::new(
            "antigravity".into(),
            skill.target,
            setup.root.clone(),
            tempfile::tempdir().unwrap(),
            String::new(),
            PathBuf::new(),
            skill.bundle.instructions,
            vec![],
            setup.log.clone(),
        );
        job.fail("skillStep");
        setup.jobs.lock().await.insert(
            job.platform.clone(),
            RegisteredJob {
                job: job.clone(),
                family: "gemini".into(),
                retry_of: Some("previous".into()),
            },
        );
        let (first, second) = tokio::join!(setup.retry("previous"), setup.retry("previous"));
        assert_eq!(first.unwrap(), job.snapshot());
        assert_eq!(second.unwrap(), job.snapshot());
    }

    #[tokio::test]
    async fn listing_uses_only_the_builds_skill_source() {
        let dir = tempfile::tempdir().unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        // 模拟不可用的远程网关。即使仓库中的 Claude Skill 完整，发布模式也应报告错误。
        let client = Client::builder()
            .no_proxy()
            .resolve("token-matrix.com", listener.local_addr().unwrap())
            .timeout(std::time::Duration::from_millis(300))
            .build()
            .unwrap();
        let setup = Setup {
            log: Arc::new(Diagnostics::new(dir.path())),
            jobs: Mutex::default(),
            client,
            root: dir.path().into(),
            pi_binary: PathBuf::new(),
            credential_change: Mutex::new(()),
        };
        let group = models::ModelFamily {
            family: "claude".into(),
            family_name: "Claude".into(),
            tools: vec!["Claude Code".into()],
        };
        let listing = setup.list_families(&[group], "fixture-only").await.unwrap();
        let platform = &listing["platforms"][0];
        if cfg!(any(all(dev, debug_assertions), feature = "local-skills")) {
            assert_eq!(platform["skillSource"], "local");
            assert_eq!(platform["available"], true);
            assert_eq!(
                listener.accept().unwrap_err().kind(),
                std::io::ErrorKind::WouldBlock
            );
        } else {
            assert_eq!(platform["available"], false);
            assert!(
                platform["unavailableReason"]
                    .as_str()
                    .unwrap()
                    .contains("远程 Skill")
            );
            assert!(listener.accept().is_ok());
        }
    }
}
