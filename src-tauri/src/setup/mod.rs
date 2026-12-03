mod catalog;
mod credential;
mod diagnostics;
mod http;
mod launch;
mod models;
mod pi;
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

use catalog::{Index, MAX_RESPONSE, Platform, ResolvedSkill};
use diagnostics::Diagnostics;
use reqwest::{Client, Url};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::{collections::HashMap, sync::Arc};
use tokio::sync::Mutex;
use zeroize::Zeroizing;

const PUBLIC_KEY: &str = include_str!(concat!(env!("OUT_DIR"), "/skill-public-key.pem"));
type Result<T> = std::result::Result<T, &'static str>;

enum SkillSource {
    Local(PathBuf),
    Published(Url, Vec<u8>),
    Missing,
}

impl SkillSource {
    fn configured(
        log: &Diagnostics,
        local_root: PathBuf,
        index_url: Option<&str>,
        key_pem: Option<&str>,
    ) -> Self {
        if index_url.is_none() && key_pem.is_none() {
            log.write(
                "INFO",
                "catalog.config",
                format_args!("使用本地 Skill 目录 {}", local_root.display()),
            );
            return Self::Local(local_root);
        }
        let url = index_url
            .and_then(|value| Url::parse(value).ok())
            .filter(|url| {
                url.scheme() == "https"
                    && url.host().is_some()
                    && url.username().is_empty()
                    && url.password().is_none()
                    && url.fragment().is_none()
            });
        let public_key = key_pem.and_then(catalog::public_key);
        if url.is_none() {
            log.write(
                "WARN",
                "catalog.config",
                format_args!("SKILL_INDEX_URL 缺失或不是有效的 HTTPS 索引地址"),
            );
        }
        if public_key.is_none() {
            let problem = if key_pem.is_none() {
                "未提供"
            } else {
                "格式无效，需要 Ed25519 公钥 PEM"
            };
            log.write(
                "WARN",
                "catalog.config",
                format_args!("SKILL_PUBLIC_KEY_FILE 公钥{problem}"),
            );
        }
        if let Some((url, key)) = url.zip(public_key) {
            log.write(
                "INFO",
                "catalog.config",
                format_args!("已加载 Skill 地址和验签公钥"),
            );
            Self::Published(url, key)
        } else {
            Self::Missing
        }
    }
}

pub struct Setup {
    log: Arc<Diagnostics>,
    jobs: Mutex<HashMap<String, Arc<task::Job>>>,
    client: Client,
    source: SkillSource,
    catalog: Mutex<Option<Index>>,
    cache: PathBuf,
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
        let client = http::client_builder().https_only(true).build()?;
        #[cfg(all(dev, debug_assertions))]
        let local_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../skills");
        #[cfg(not(all(dev, debug_assertions)))]
        let local_root = resources.join("skills");
        let source = SkillSource::configured(
            &log,
            local_root,
            option_env!("SKILL_INDEX_URL")
                .map(str::trim)
                .filter(|s| !s.is_empty()),
            option_env!("SKILL_PUBLIC_KEY_FILE")
                .filter(|s| !s.trim().is_empty())
                .map(|_| PUBLIC_KEY),
        );
        Ok(Self {
            log: Arc::new(log),
            jobs: Mutex::new(HashMap::new()),
            client,
            source,
            catalog: Mutex::new(None),
            cache: data.join("skills-index.json"),
            pi_binary: pi::binary_path(&resources),
            credential_change: Mutex::new(()),
        })
    }

    async fn fetch_index(&self, url: &Url, key: &[u8]) -> Result<(Index, Vec<u8>)> {
        let bytes = self
            .get_public(url.clone(), "catalog.http", "Skill 索引")
            .await?;
        let index = catalog::parse_index(&bytes, key)?;
        Ok((index, bytes))
    }

    async fn get_public(
        &self,
        url: Url,
        stage: &'static str,
        endpoint: &'static str,
    ) -> Result<Vec<u8>> {
        let (status, bytes) = http::get(&self.log, stage, endpoint, self.client.get(url)).await?;
        if !status.is_success() {
            return Err("network");
        }
        Ok(bytes)
    }

    async fn refresh(&self) -> (Vec<Platform>, Option<&'static str>) {
        if let SkillSource::Local(root) = &self.source {
            return match catalog::local::platforms(root, &self.log) {
                Ok(platforms) => (platforms, None),
                Err(code) => {
                    self.log.write(
                        "WARN",
                        "catalog.local",
                        format_args!("读取本地目录失败：{code}"),
                    );
                    (
                        fallback_platforms(),
                        Some("暂时无法读取安装信息，请稍后重试。"),
                    )
                }
            };
        }
        let mut current = self.catalog.lock().await;
        let SkillSource::Published(url, key) = &self.source else {
            self.log.write(
                "WARN",
                "catalog.refresh",
                format_args!("跳过读取：构建缺少有效的 Skill 发布配置"),
            );
            return (fallback_platforms(), Some("此版本暂不支持自动安装。"));
        };
        if current.is_none() {
            match std::fs::read(&self.cache) {
                Ok(bytes) if bytes.len() <= MAX_RESPONSE => match catalog::parse_index(&bytes, key)
                {
                    Ok(index) => {
                        self.log.write(
                            "INFO",
                            "catalog.cache",
                            format_args!("已加载已验证缓存，修订号 {}", index.revision),
                        );
                        *current = Some(index);
                    }
                    Err(code) => self.log.write(
                        "WARN",
                        "catalog.cache",
                        format_args!("缓存校验失败：{code}"),
                    ),
                },
                Ok(_) => self
                    .log
                    .write("WARN", "catalog.cache", format_args!("缓存超过大小上限")),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    self.log
                        .write("INFO", "catalog.cache", format_args!("没有本机缓存"));
                }
                Err(error) => self.log.write(
                    "WARN",
                    "catalog.cache",
                    format_args!("读取缓存失败：{}", error.kind()),
                ),
            }
        }
        let mut warning = None;
        match self.fetch_index(url, key).await {
            Ok((index, bytes))
                if current
                    .as_ref()
                    .is_none_or(|previous| index.revision > previous.revision) =>
            {
                self.log.write(
                    "INFO",
                    "catalog.verify",
                    format_args!(
                        "验签通过，启用修订号 {}，包含 {} 个平台",
                        index.revision,
                        index.skills.len()
                    ),
                );
                *current = Some(index);
                if let Some(parent) = self.cache.parent() {
                    let _ = std::fs::create_dir_all(parent);
                    let staged = self.cache.with_extension("tmp");
                    match std::fs::write(&staged, bytes)
                        .and_then(|()| std::fs::rename(staged, &self.cache))
                    {
                        Ok(()) => {
                            self.log
                                .write("INFO", "catalog.cache", format_args!("已保存签名目录"))
                        }
                        Err(error) => self.log.write(
                            "WARN",
                            "catalog.cache",
                            format_args!("保存缓存失败：{}", error.kind()),
                        ),
                    }
                }
            }
            Ok((index, _)) => self.log.write(
                "INFO",
                "catalog.verify",
                format_args!("验签通过，收到修订号 {}，保留当前目录", index.revision),
            ),
            Err(code) => {
                self.log.write(
                    "WARN",
                    "catalog.refresh",
                    format_args!("目录更新失败：{code}；缓存可用={}", current.is_some()),
                );
                warning = Some(if current.is_some() {
                    "暂时无法更新安装信息，正在使用上次已验证的目录。"
                } else {
                    "暂时无法获取安装信息，请检查网络后重试。"
                })
            }
        }
        let platforms = match current.as_ref() {
            Some(index) => index.skills.iter().map(catalog::Skill::platform).collect(),
            None => fallback_platforms(),
        };
        (platforms, warning)
    }

    async fn target(&self, platform: &str) -> Result<ResolvedSkill> {
        if let SkillSource::Local(root) = &self.source {
            return catalog::local::target(root, platform, &self.log);
        }
        let SkillSource::Published(url, _) = &self.source else {
            return Err("unavailable");
        };
        self.refresh().await;
        let guard = self.catalog.lock().await;
        let skill = guard
            .as_ref()
            .and_then(|index| index.skills.iter().find(|skill| skill.platform == platform))
            .ok_or("unavailable")?;
        if !skill.platform().available {
            return Err("unavailable");
        }
        let package = url.join(&skill.path).map_err(|_| "protocol")?;
        let bytes = self.get_public(package, "skill.http", "Skill 包").await?;
        let result = skill.resolve(&bytes);
        match result {
            Ok(_) => self.log.write(
                "INFO",
                "skill.verify",
                format_args!("Skill 摘要和安装目标校验通过"),
            ),
            Err(code) => self.log.write(
                "WARN",
                "skill.verify",
                format_args!("Skill 校验失败：{code}"),
            ),
        }
        result
    }

    async fn start(&self, platform: &str, key: Option<Zeroizing<String>>) -> Result<Value> {
        let _guard = self.credential_change.lock().await;
        if let Some(job) = self
            .jobs
            .lock()
            .await
            .get(platform)
            .filter(|j| j.status() == "running")
        {
            return Ok(job.snapshot());
        }
        if !catalog::valid_id(platform) {
            return Err("unavailable");
        }
        self.log
            .write("INFO", "setup.start", format_args!("开始准备 {platform}"));
        let skill = self.target(platform).await.inspect_err(|code| {
            self.log.write(
                "WARN",
                "skill.target",
                format_args!("无法确定安装目标：{code}"),
            )
        })?;
        self.log.write(
            "INFO",
            "credentials.read",
            format_args!(
                "使用{}",
                if key.is_some() {
                    "本次提交的密钥"
                } else {
                    "本机已保存的密钥"
                }
            ),
        );
        let credential = match key {
            Some(key) => key,
            None => load_key(platform)?.ok_or("invalidKey")?,
        };
        if credential.is_empty()
            || credential.len() > 4096
            || !credential.bytes().all(|byte| byte.is_ascii_graphic())
        {
            return Err("invalidKey");
        }
        let models = models::bootstrap(
            &self.pi_binary,
            platform,
            &skill.target,
            &credential,
            &self.log,
        )
        .await?;
        let mut startup = models.startup.iter();
        let mut last_failure = None;
        let (pi_model, workspace) = loop {
            let selected = startup.next().ok_or(last_failure.unwrap_or("noPiModel"))?;
            let model = models::PiModel {
                pi: &selected.model,
                pi_api: &selected.api,
            };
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
        let root = self.cache.parent().ok_or("storage")?.join("setup");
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
        self.jobs.lock().await.insert(platform.into(), job.clone());
        job.start(credential);
        Ok(job.snapshot())
    }

    async fn job(&self, id: &str) -> Result<Arc<task::Job>> {
        self.jobs
            .lock()
            .await
            .values()
            .find(|j| j.id == id)
            .cloned()
            .ok_or("unavailable")
    }
}

fn fallback_platforms() -> Vec<Platform> {
    [
        ("codex", "Codex"),
        ("claude", "Claude"),
        ("gemini", "Gemini"),
    ]
    .into_iter()
    .map(|(id, name)| Platform {
        id: id.into(),
        name: name.into(),
        available: false,
    })
    .collect()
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

fn load_key(platform: &str) -> Result<Option<Zeroizing<String>>> {
    match key_entry(platform)?.get_password() {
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
    ChooseDirectory,
    Catalog,
    HasKey {
        platform: String,
    },
    Task {
        platform: String,
    },
    Start {
        platform: String,
        key: Option<String>,
    },
    RemoveKey {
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
        Action::ChooseDirectory => {
            use tauri_plugin_dialog::DialogExt;
            let (send, receive) = tokio::sync::oneshot::channel();
            window.dialog().file().pick_folder(move |path| {
                let _ = send.send(path.and_then(|p| p.into_path().ok()));
            });
            Ok(json!(receive.await.map_err(|_| "launch")?))
        }
        Action::Catalog => {
            let (platforms, message) = setup.refresh().await;
            Ok(
                json!({ "platforms": platforms, "message": message, "canRetry": !matches!(setup.source, SkillSource::Missing) }),
            )
        }
        Action::HasKey { platform } => {
            let _guard = setup.credential_change.lock().await;
            let saved = load_key(&platform)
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
        Action::Task { platform } if catalog::valid_id(&platform) => Ok(setup
            .jobs
            .lock()
            .await
            .get(&platform)
            .map(|j| j.snapshot())
            .unwrap_or(Value::Null)),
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
        Action::Retry { task_id } => {
            let _guard = setup.credential_change.lock().await;
            let job = setup.job(&task_id).await?;
            if matches!(job.status(), "failed" | "cancelled") {
                job.start(load_key(&job.platform)?.ok_or("invalidKey")?);
            }
            Ok(job.snapshot())
        }
        Action::Launch { task_id, directory } => {
            let _guard = setup.credential_change.lock().await;
            let job = setup.job(&task_id).await?;
            if job.status() != "ready" {
                return Err("launch");
            }
            job.launch(directory.as_deref()).await?;
            Ok(Value::Null)
        }
        Action::Start { platform, key } => setup
            .start(&platform, key.map(Zeroizing::new))
            .await
            .inspect_err(|code| {
                setup
                    .log
                    .write("WARN", "setup.result", format_args!("准备结束：{code}"))
            }),
        Action::RemoveKey { platform } => {
            let _guard = setup.credential_change.lock().await;
            let existing = setup.jobs.lock().await.get(&platform).cloned();
            if let Some(job) = &existing {
                job.cancel().await;
            }
            let root = setup.cache.parent().ok_or("storage")?.join("setup");
            if !catalog::valid_id(&platform) {
                return Err("unavailable");
            }
            std::fs::create_dir_all(&root).map_err(|_| "storage")?;
            let lock = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(root.join(format!(".pi-{platform}.lock")))
                .map_err(|_| "storage")?;
            lock.try_lock().map_err(|_| "clientBusy")?;
            if platform == "gemini" {
                launch::remove_gemini_key(&setup.pi_binary, &root).await?;
            }
            match client_key_entry(&platform)?.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => (),
                Err(_) => return Err("storage"),
            }
            match key_entry(&platform)?.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => {
                    setup.jobs.lock().await.remove(&platform);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(all(dev, debug_assertions))]
    #[tokio::test]
    async fn reads_bundled_skills_on_refresh_and_resolves_local_targets() {
        use std::{fs, time::SystemTime};

        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let data =
            std::env::temp_dir().join(format!("agent-init-skills-{}-{nonce}", std::process::id()));
        let log = Diagnostics::new(&data);
        let bundled = data.join("resources/skills");
        let repository = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../skills");
        for platform in ["codex", "claude", "gemini"] {
            let folder = format!("setup-{platform}");
            fs::create_dir_all(bundled.join(&folder)).unwrap();
            for file in ["manifest.json", "SKILL.md"] {
                fs::copy(
                    repository.join(&folder).join(file),
                    bundled.join(&folder).join(file),
                )
                .unwrap();
            }
        }
        let source = SkillSource::configured(&log, bundled, None, None);
        assert!(matches!(&source, SkillSource::Local(_)));
        let mut setup = Setup {
            source,
            log: Arc::new(log),
            jobs: Mutex::new(HashMap::new()),
            client: Client::new(),
            catalog: Mutex::new(None),
            cache: data.join("skills-index.json"),
            pi_binary: data.join("unused"),
            credential_change: Mutex::new(()),
        };
        let (list, warning) = setup.refresh().await;
        assert!(warning.is_none());
        for id in ["codex", "claude", "gemini"] {
            assert!(
                list.iter()
                    .any(|platform| platform.id == id && platform.available)
            );
            assert!(setup.target(id).await.is_ok());
        }
        let messages = fs::read_to_string(data.join("logs/setup.log")).unwrap();
        assert!(messages.contains("[catalog.local]"));
        assert!(!messages.contains("WARN"));
        assert!(!setup.cache.exists());

        let root = data.join("skills");
        let folder = root.join("setup-example");
        fs::create_dir_all(&folder).unwrap();
        let arch = match std::env::consts::ARCH {
            "x86_64" => "x64",
            "aarch64" => "arm64",
            _ => panic!("fixture requires a supported target architecture"),
        };
        let mut manifest = json!({
            "schemaVersion": 1, "name": "setup-example", "platform": "example",
            "displayName": "Example", "version": "1.0.0",
            "steps": ["detect", "download", "install", "configure", "verify"], "targets": []
        });
        fs::write(
            folder.join("SKILL.md"),
            "---\nname: setup-example\n---\n测试步骤\n",
        )
        .unwrap();
        fs::write(folder.join("manifest.json"), manifest.to_string()).unwrap();
        setup.source = SkillSource::Local(root);
        let (list, warning) = setup.refresh().await;
        assert!(warning.is_none() && !list[0].available);
        assert!(matches!(setup.target("example").await, Err("unavailable")));
        manifest["targets"] = json!([{
            "os": std::env::consts::OS, "arch": arch, "product": "example-cli",
            "connection": {"protocol": "responses", "baseUrl": "https://token-matrix.com/v1"}
        }]);
        fs::write(folder.join("manifest.json"), manifest.to_string()).unwrap();
        assert!(setup.refresh().await.0[0].available);
        assert_eq!(
            setup
                .target("example")
                .await
                .unwrap()
                .target
                .connection
                .protocol,
            "responses"
        );
        fs::remove_file(folder.join("SKILL.md")).unwrap();
        assert!(setup.refresh().await.1.is_some());
        assert!(matches!(setup.target("example").await, Err("localRead")));
        assert!(matches!(
            SkillSource::configured(
                &setup.log,
                data.join("skills"),
                Some("https://example.invalid"),
                None
            ),
            SkillSource::Missing
        ));
        fs::remove_dir_all(data).unwrap();
    }
}
