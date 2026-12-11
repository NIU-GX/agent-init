use super::{
    Diagnostics, Result, Setup, connection_entry, installed, launch::VerifiedEntry,
    load_connection, models, pi,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use zeroize::Zeroizing;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Component {
    Ccswitch,
    Orca,
    Codex,
    Claude,
    Agy,
}

impl Component {
    fn id(self) -> &'static str {
        match self {
            Self::Ccswitch => "ccswitch",
            Self::Orca => "orca",
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::Agy => "agy",
        }
    }
    fn title(self) -> &'static str {
        match self {
            Self::Ccswitch => "CC Switch",
            Self::Orca => "Orca",
            Self::Codex => "Codex CLI",
            Self::Claude => "Claude Code",
            Self::Agy => "Antigravity CLI",
        }
    }
    fn agent(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Codex => Some(("gpt", "Codex")),
            Self::Claude => Some(("claude", "Claude Code")),
            Self::Agy => Some(("gemini", "Antigravity CLI")),
            _ => None,
        }
    }
    fn minimum_version(self) -> Option<semver::Version> {
        match self {
            Self::Ccswitch => Some(semver::Version::new(4, 0, 50)),
            Self::Orca => Some(semver::Version::new(1, 4, 298)),
            _ => None,
        }
    }
    fn check_version(self, value: Option<&str>) -> Result<()> {
        let Some(minimum) = self.minimum_version() else {
            return Ok(());
        };
        let raw = value.ok_or("clientVersionFailed")?.trim();
        let actual = semver::Version::parse(raw.strip_prefix('v').unwrap_or(raw))
            .map_err(|_| "clientVersionFailed")?;
        if actual.cmp_precedence(&minimum).is_lt() {
            return Err("upgradeRequired");
        }
        Ok(())
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Receipt {
    entry: VerifiedEntry,
    // 导入请求一经交付就持久化，断线、重试或重启后继续验证同一条目。
    submitted: bool,
    verified_key: Option<String>,
}
impl Receipt {
    fn validate(&self, component: Component) -> Result<()> {
        component.check_version(self.entry.version.as_deref())?;
        self.entry.validate()
    }
}
fn receipt_path(root: &Path, c: Component) -> PathBuf {
    root.join(format!("suite-{}.json", c.id()))
}
fn receipt(root: &Path, c: Component) -> Result<Option<Receipt>> {
    match fs::File::open(receipt_path(root, c)) {
        Ok(f) => serde_json::from_reader(f)
            .map(Some)
            .map_err(|_| "recordStorage"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err("recordStorage"),
    }
}
fn save(root: &Path, c: Component, r: &Receipt) -> Result<()> {
    fs::create_dir_all(root).map_err(|_| "recordStorage")?;
    let mut f = tempfile::NamedTempFile::new_in(root).map_err(|_| "recordStorage")?;
    serde_json::to_writer(&mut f, r).map_err(|_| "recordStorage")?;
    f.as_file().sync_all().map_err(|_| "recordStorage")?;
    f.persist(receipt_path(root, c))
        .map_err(|_| "recordStorage")?;
    Ok(())
}
#[derive(Clone, Serialize)]
struct Row {
    id: Component,
    name: &'static str,
    status: &'static str,
    message: String,
}
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct State {
    rows: Vec<Row>,
    running: bool,
    revision: u64,
    started_at: u64,
    events: std::collections::VecDeque<String>,
}
#[derive(Default)]
pub(super) struct Suite {
    gate: tokio::sync::Mutex<()>,
    state: Arc<Mutex<State>>,
}
impl Suite {
    pub fn snapshot(&self) -> Value {
        json!(*self.state.lock().unwrap())
    }
    fn row(&self, c: Component, status: &'static str, msg: &str) {
        let mut s = self.state.lock().unwrap();
        if let Some(r) = s.rows.iter_mut().find(|r| r.id == c) {
            r.status = status;
            r.message = msg.into();
            s.revision += 1;
        }
    }
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
pub(super) struct Progress {
    pub id: String,
    component: Component,
    state: Arc<Mutex<State>>,
    log: Arc<Diagnostics>,
    local_action_started: std::sync::atomic::AtomicBool,
}
impl Progress {
    fn new(setup: &Setup, c: Component) -> Self {
        Self {
            id: format!("suite-{}-{}", now(), c.id()),
            component: c,
            state: setup.suite.state.clone(),
            log: setup.log.clone(),
            local_action_started: false.into(),
        }
    }
    pub fn tool_started(&self, tool: &str) {
        if !matches!(tool, "read" | "setup_progress") {
            self.local_action_started
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
    fn can_switch_model(&self, code: &str) -> bool {
        matches!(
            code,
            "piInference"
                | "piInferenceTimeout"
                | "piUpstream"
                | "rateLimited"
                | "network"
                | "probePermission"
        ) && !self
            .local_action_started
            .load(std::sync::atomic::Ordering::Relaxed)
    }
    pub fn event(&self, msg: String) {
        self.log.write(
            "INFO",
            "suite.activity",
            format_args!("任务={}，{}，{msg}", self.id, self.component.title()),
        );
        let mut s = self.state.lock().unwrap();
        if let Some(r) = s.rows.iter_mut().find(|r| r.id == self.component) {
            r.message = msg.clone();
        }
        let elapsed = now().saturating_sub(s.started_at) / 1000;
        if s.events.len() >= 120 {
            s.events.pop_front();
        }
        s.events
            .push_back(format!("+{elapsed}s · {} · {msg}", self.component.title()));
        s.revision += 1;
    }
}
fn plan(families: &[models::ModelFamily]) -> Vec<Component> {
    let mut ids = vec![Component::Ccswitch, Component::Orca];
    for c in [Component::Codex, Component::Claude, Component::Agy] {
        let (family, tool) = c.agent().unwrap();
        if families
            .iter()
            .any(|g| g.family == family && g.tools.iter().any(|t| t.eq_ignore_ascii_case(tool)))
        {
            ids.push(c);
        }
    }
    if ids.len() == 2 {
        ids.clear();
    }
    ids
}
pub(super) async fn connect(setup: &Setup, supplied: Option<Zeroizing<String>>) -> Result<Value> {
    if supplied.is_none() && !setup.suite.state.lock().unwrap().rows.is_empty() {
        return Ok(setup.suite.snapshot());
    }
    let _guard = setup.suite.gate.try_lock().map_err(|_| "connectionBusy")?;
    let _credential = setup.credential_change.lock().await;
    let old = load_connection()?;
    let legacy = if old.is_none() && supplied.is_none() {
        super::legacy_connection()?
    } else {
        None
    };
    let Some(key) = supplied.as_ref().or(old.as_ref()).or(legacy.as_ref()) else {
        return Ok(Value::Null);
    };
    if key.is_empty() || key.len() > 4096 || !key.bytes().all(|c| c.is_ascii_graphic()) {
        return Err("invalidKey");
    }
    let catalog = models::discover(&setup.pi_binary, key, &setup.log).await?;
    let ids = plan(&catalog.platforms);
    setup.log.write(
        "INFO",
        "suite.plan",
        format_args!(
            "已识别 {} 个模型家族，计划组件 {} 项",
            catalog.platforms.len(),
            ids.len()
        ),
    );
    let hash = installed::key_hash(key);
    let mut rows = Vec::new();
    for c in ids {
        let saved = receipt(&setup.root, c)?;
        let mut pending_message = String::new();
        if let Some(minimum) = c.minimum_version() {
            pending_message = match saved
                .as_ref()
                .map(|r| c.check_version(r.entry.version.as_deref()))
            {
                Some(Err("upgradeRequired")) => format!("原安装版本低于 {minimum}，待升级"),
                Some(Err(_)) => format!("需重新检测版本，最低要求 {minimum}"),
                _ => format!("将检测现有安装，最低要求 {minimum}"),
            };
        }
        let (status, message) = match saved.filter(|r| r.validate(c).is_ok()) {
            Some(r)
                if c.agent().is_none()
                    || (r.verified_key.as_ref() == Some(&hash)
                        && check_live_config(c, key).is_ok()) =>
            {
                ("ready", "已记录安装入口")
            }
            Some(r) if r.submitted => ("waiting", "已提交导入，导入后可验证连接"),
            Some(_) => ("prepared", "已安装，可按需导入到 CC Switch"),
            _ if !pending_message.is_empty() => ("pending", pending_message.as_str()),
            _ => ("pending", "等待安装"),
        };
        rows.push(Row {
            id: c,
            name: c.title(),
            status,
            message: message.into(),
        });
    }
    if old.as_ref() != Some(key) {
        setup.log.clear_all_models();
        connection_entry()?
            .set_password(key)
            .map_err(|_| "storage")?;
    }
    let mut state = setup.suite.state.lock().unwrap();
    *state = State {
        rows,
        revision: state.revision + 1,
        ..Default::default()
    };
    Ok(json!(*state))
}
fn open_gui(root: &Path, c: Component, link: Option<&reqwest::Url>) -> Result<()> {
    if c.agent().is_some() {
        return Err("launch");
    }
    let r = receipt(root, c)?.ok_or("launch")?;
    r.validate(c)?;
    #[cfg(target_os = "macos")]
    if let Some(url) = link {
        let app = r
            .entry
            .program
            .ancestors()
            .find(|path| path.extension().is_some_and(|ext| ext == "app"))
            .ok_or("launch")?;
        let status = std::process::Command::new("/usr/bin/open")
            .arg("-a")
            .arg(app)
            .arg(url.as_str())
            .status()
            .map_err(|_| "launch")?;
        return if status.success() {
            Ok(())
        } else {
            Err("launch")
        };
    }
    let mut cmd = std::process::Command::new(&r.entry.program);
    if c == Component::Orca {
        // 新装的 Agent 所在目录可能尚未出现在安装助手继承的 PATH 中。
        let mut dirs = Vec::new();
        for agent in [Component::Codex, Component::Claude, Component::Agy] {
            if let Some(saved) = receipt(root, agent)? {
                if let Some(parent) = saved.entry.program.parent() {
                    dirs.push(parent.to_owned());
                }
                if let Some(js) = saved.entry.script.as_ref() {
                    for ancestor in js.ancestors() {
                        if ancestor.ends_with("node_modules") {
                            if let Some(prefix) = ancestor.parent() {
                                dirs.push(prefix.into());
                            }
                            break;
                        }
                    }
                }
            }
        }
        dirs.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        cmd.env("PATH", std::env::join_paths(dirs).map_err(|_| "launch")?);
    }
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if let Some(link) = link {
        cmd.arg(link.as_str());
    }
    cmd.spawn().map_err(|_| "launch")?;
    Ok(())
}
pub(super) fn open(setup: &Setup, id: &str) -> Result<Value> {
    let c = match id {
        "orca" => Component::Orca,
        "ccswitch" => Component::Ccswitch,
        _ => return Err("launch"),
    };
    open_gui(&setup.root, c, None)?;
    Ok(Value::Null)
}
pub(super) async fn reimport(setup: &Setup, id: &str) -> Result<Value> {
    let _guard = setup.suite.gate.try_lock().map_err(|_| "clientBusy")?;
    let c = setup
        .suite
        .state
        .lock()
        .unwrap()
        .rows
        .iter()
        .find(|r| r.id.id() == id && matches!(r.status, "prepared" | "waiting"))
        .map(|r| r.id)
        .ok_or("unavailable")?;
    let mut r = receipt(&setup.root, c)?.ok_or("instanceChanged")?;
    r.validate(c)?;
    let key = load_connection()?.ok_or("invalidKey")?;
    let was_submitted = r.submitted;
    r.submitted = true;
    save(&setup.root, c, &r)?;
    if let Err(code) = open_gui(
        &setup.root,
        Component::Ccswitch,
        Some(&import_link(c, &key, &r.entry.model)?),
    ) {
        if !was_submitted {
            r.submitted = false;
            save(&setup.root, c, &r)?;
        }
        return Err(code);
    }
    setup
        .suite
        .row(c, "waiting", "已打开 CC Switch 导入窗口，完成后可验证连接");
    Progress::new(setup, c).event("用户选择导入此 Agent，已打开 CC Switch 供应商导入窗口".into());
    Ok(json!(*setup.suite.state.lock().unwrap()))
}
fn import_link(c: Component, key: &str, model: &str) -> Result<reqwest::Url> {
    let endpoint = match c {
        Component::Codex => "https://token-matrix.com/v1",
        Component::Claude | Component::Agy => "https://token-matrix.com",
        _ => return Err("unavailable"),
    };
    let mut url = reqwest::Url::parse("ccswitch://v1/import").unwrap();
    url.query_pairs_mut().extend_pairs([
        ("resource", "provider"),
        ("app", c.id()),
        ("name", "Token Matrix"),
        ("homepage", "https://token-matrix.com"),
        ("endpoint", endpoint),
        ("apiKey", key),
        ("model", model),
        ("enabled", "true"),
    ]);
    Ok(url)
}
async fn run_component_skill<'a>(
    binary: &Path,
    instructions: &str,
    root: &Path,
    c: Component,
    models: &'a models::Models,
    key: &str,
    p: &Progress,
    gateway_for: impl Fn(&str) -> Result<&'a str>,
) -> Result<(&'a models::StartupModel, tempfile::TempDir, Value)> {
    let mut candidates = models.startup.iter().peekable();
    loop {
        let startup = candidates.next().ok_or("noPiModel")?;
        p.event(format!(
            "Pi 正在使用 {}（{}）执行安装 Skill",
            models::diagnostic_name(&startup.model, key),
            startup.api
        ));
        p.log
            .record_models(c.id(), &models.group.family, &startup.model, None, key);
        let gateway = gateway_for(&startup.api)?;
        let dir = tempfile::tempdir().map_err(|_| "piWorkspace")?;
        let config = json!({"providers":{"token-matrix":{"baseUrl":gateway,"api":startup.api,"apiKey":"$TOKEN_MATRIX_API_KEY","models":[{"id":startup.model,"name":startup.model}]}}});
        fs::create_dir(dir.path().join("agent"))
            .and_then(|_| fs::write(dir.path().join("agent/models.json"), config.to_string()))
            .map_err(|_| "piWorkspace")?;
        let context = json!({"operation":"installComponent","platform":c.id(),"minimumVersion":c.minimum_version().map(|v| v.to_string()),"os":std::env::consts::OS,"arch":std::env::consts::ARCH,"root":root,"candidates":models.candidates,"piModel":startup.model,"piProvider":{"model":startup.model,"baseUrl":gateway,"api":startup.api}});

        let attempt = pi::execute_skill(
            binary,
            dir.path(),
            instructions,
            context,
            key,
            &p.log,
            None,
            Some(p),
        )
        .await;
        match attempt {
            Ok(result) => return Ok((startup, dir, result)),
            Err(code) if candidates.peek().is_some() && p.can_switch_model(code) => {
                p.event(format!(
                    "当前模型未完成请求（{code}），正在切换到下一授权模型"
                ));
            }
            Err(code) => return Err(code),
        }
    }
}
async fn install(
    setup: &Setup,
    instructions: &str,
    c: Component,
    models: &models::Models,
    key: &str,
    p: &Progress,
) -> Result<Receipt> {
    let (startup, dir, result) = run_component_skill(
        &setup.pi_binary,
        instructions,
        &setup.root,
        c,
        models,
        key,
        p,
        |api| match api {
            "openai-responses" | "openai-completions" => Ok("https://token-matrix.com/v1"),
            "anthropic-messages" | "google-generative-ai" => Ok("https://token-matrix.com"),
            _ => Err("piProtocol"),
        },
    )
    .await?;
    let program = PathBuf::from(result["program"].as_str().ok_or("skillIncomplete")?);
    let script = result["script"].as_str().map(PathBuf::from);
    let model = result["model"].as_str().unwrap_or_default().to_owned();
    if c.agent().is_some() && !models.candidates.iter().any(|v| v["model"] == model) {
        return Err("noClientModel");
    }
    let version = result["version"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() < 100)
        .ok_or("clientVersionFailed")?;
    c.check_version(Some(version))?;
    if let Some(minimum) = c.minimum_version() {
        p.event(format!("已核验版本 {version}，满足最低要求 {minimum}"));
    }
    validate_name(c, &program, script.as_deref())?;
    if c.agent().is_some() {
        setup.log.record_models(
            c.id(),
            &models.group.family,
            &startup.model,
            Some(&model),
            key,
        );
    }
    let hashes = std::iter::once(&program)
        .chain(script.iter())
        .map(|path| {
            use sha2::{Digest, Sha256};
            if !path.is_absolute() || !path.is_file() || path.starts_with(dir.path()) {
                return Err("instanceChanged");
            }
            let mut digest = Sha256::new();
            std::io::copy(
                &mut fs::File::open(path).map_err(|_| "instanceChanged")?,
                &mut digest,
            )
            .map_err(|_| "instanceChanged")?;
            Ok(format!("{:x}", digest.finalize()))
        })
        .collect::<Result<Vec<_>>>()?;
    let r = Receipt {
        entry: VerifiedEntry {
            program,
            script,
            desktop: c.agent().is_none(),
            args: vec![],
            hashes,
            model,
            version: Some(version.into()),
            probe: None,
            probe_hash: None,
            bridge: None,
        },
        submitted: false,
        verified_key: None,
    };
    Ok(r)
}
fn validate_name(c: Component, path: &Path, script: Option<&Path>) -> Result<()> {
    let filename = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_lowercase();
    let name = filename.strip_suffix(".exe").unwrap_or(&filename);
    let valid = match (c, script) {
        (Component::Codex | Component::Claude, Some(js)) => {
            name == "node"
                && js.is_absolute()
                && js.ends_with(if c == Component::Codex {
                    "bin/codex.js"
                } else {
                    "cli.js"
                })
        }
        (_, Some(_)) => false,
        (Component::Ccswitch, None) => {
            matches!(name, "cc-switch" | "cc switch")
                || name.starts_with("cc-switch-") && name.ends_with(".appimage")
        }
        (Component::Orca, None) => matches!(
            name,
            "orca" | "orca-ide" | "orca-linux.appimage" | "orca-linux-arm64.appimage"
        ),
        (c, None) => name == c.id(),
    };
    if valid { Ok(()) } else { Err("unknownSource") }
}
async fn prepare(
    setup: &Setup,
    instructions: &str,
    c: Component,
    fallback: Component,
    key: &str,
    p: &Progress,
) -> Result<bool> {
    let (family, tool) = c
        .agent()
        .or_else(|| fallback.agent())
        .ok_or("noClientModel")?;
    p.event("正在读取授权模型和兼容协议".into());
    let models = models::bootstrap(&setup.pi_binary, tool, family, key, &setup.log).await?;
    let r = match receipt(&setup.root, c)? {
        Some(r)
            if r.validate(c).is_ok()
                && (c.agent().is_none()
                    || models
                        .candidates
                        .iter()
                        .any(|m| m["model"] == r.entry.model)) =>
        {
            r
        }
        old => {
            if let Some(minimum) = c.minimum_version() {
                p.event(format!("正在检测已有安装，低于 {minimum} 时通过原渠道升级"));
            }
            let mut new = install(setup, instructions, c, &models, key, p).await?;
            if let Some(previous) = old {
                new.submitted = previous.submitted;
            }
            save(&setup.root, c, &new)?;
            new
        }
    };
    if c.agent().is_none() {
        return Ok(true);
    }
    if r.verified_key.as_deref() == Some(&installed::key_hash(key))
        && check_live_config(c, key).is_ok()
    {
        return Ok(true);
    }
    p.event("安装入口已准备，可在安装完成后按需导入到 CC Switch".into());
    Ok(false)
}
pub(super) async fn run(setup: &Setup, retry: bool) -> Result<Value> {
    let _guard = setup.suite.gate.try_lock().map_err(|_| "clientBusy")?;
    let key = load_connection()?.ok_or("invalidKey")?;
    let ids: Vec<_> = setup
        .suite
        .state
        .lock()
        .unwrap()
        .rows
        .iter()
        .map(|r| r.id)
        .collect();
    let fallback = *ids.get(2).ok_or("noClientModel")?;
    let instructions = if cfg!(any(all(dev, debug_assertions), feature = "local-skills")) {
        super::catalog::LOCAL_SUITE.to_owned()
    } else {
        let url = super::catalog::SUITE_ENDPOINT;
        let (_, doc) = super::catalog::load_suite(&setup.log, url, setup.client.get(url), &key).await?;
        doc
    };
    {
        let mut s = setup.suite.state.lock().unwrap();
        s.running = true;
        if s.started_at == 0 {
            s.started_at = now();
        }
        s.revision += 1;
    }
    for c in ids {
        let state = setup
            .suite
            .state
            .lock()
            .unwrap()
            .rows
            .iter()
            .find(|r| r.id == c)
            .map(|r| r.status);
        if state == Some("failed") && !retry {
            continue;
        }
        if matches!(state, Some("prepared" | "waiting")) {
            continue;
        }
        if state == Some("ready")
            && receipt(&setup.root, c)
                .ok()
                .flatten()
                .is_some_and(|r| r.validate(c).is_ok())
        {
            continue;
        }
        let p = Progress::new(setup, c);
        setup.suite.row(c, "running", "开始准备组件");
        match prepare(setup, &instructions, c, fallback, &key, &p).await {
            Ok(true) => {
                p.event("组件安装入口已核验".into());
                setup.suite.row(c, "ready", "已就绪");
            }
            Ok(false) => {
                let submitted = receipt(&setup.root, c)?.is_some_and(|r| r.submitted);
                if submitted {
                    setup
                        .suite
                        .row(c, "waiting", "已提交导入，导入后可验证连接");
                } else {
                    setup
                        .suite
                        .row(c, "prepared", "已安装，可按需导入到 CC Switch");
                }
            }
            Err(code) => {
                p.event(format!("组件未完成 · {code}"));
                setup.suite.row(c, "failed", code);
                if c.agent().is_none() {
                    break;
                }
            }
        }
    }
    let mut s = setup.suite.state.lock().unwrap();
    s.running = false;
    s.revision += 1;
    Ok(json!(*s))
}

pub(super) async fn confirm(setup: &Setup, id: &str) -> Result<Value> {
    let _guard = setup.suite.gate.try_lock().map_err(|_| "clientBusy")?;
    let c = setup
        .suite
        .state
        .lock()
        .unwrap()
        .rows
        .iter()
        .find(|r| r.id.id() == id && r.status == "waiting")
        .map(|r| r.id)
        .ok_or("unavailable")?;
    let key = load_connection()?.ok_or("invalidKey")?;
    let mut r = receipt(&setup.root, c)?.ok_or("instanceChanged")?;
    let p = Progress::new(setup, c);
    {
        let mut s = setup.suite.state.lock().unwrap();
        s.running = true;
        s.revision += 1;
        if s.started_at == 0 {
            s.started_at = now();
        }
    }
    setup.suite.row(c, "running", "验证 CC Switch 配置");
    p.event("使用客户端自身的连接配置验证模型回复".into());
    let result = async {
        // 确认对话框关闭并不表示供应商已激活。先只读核对 live 配置，再验证普通启动入口。
        check_live_config(c, &key)?;
        probe(c, &r.entry).await?;
        r.verified_key = Some(installed::key_hash(&key));
        save(&setup.root, c, &r)
    }
    .await;
    match result {
        Ok(()) => {
            p.event("模型回复验证通过".into());
            setup.suite.row(c, "ready", "连接已验证");
        }
        Err(code) => {
            p.event(format!("连接验证未通过 · {code}"));
            setup.suite.row(
                c,
                "waiting",
                &format!("验证未通过，可修正配置后重试 · {code}"),
            );
        }
    }
    let mut s = setup.suite.state.lock().unwrap();
    s.running = false;
    s.revision += 1;
    Ok(json!(*s))
}
async fn probe(c: Component, entry: &VerifiedEntry) -> Result<()> {
    entry.validate()?;
    let dir = tempfile::Builder::new()
        .prefix("agent-init-verify-")
        .tempdir()
        .map_err(|_| "piWorkspace")?;
    let challenge = format!("OK-{}", dir.path().file_name().unwrap().to_string_lossy());
    let prompt = format!("Reply with only {challenge}");
    let mut cmd = tokio::process::Command::new(&entry.program);
    if let Some(js) = &entry.script {
        cmd.arg(js);
    }
    match c {
        Component::Codex => {
            cmd.args([
                "exec",
                "--skip-git-repo-check",
                "--sandbox",
                "read-only",
                "--output-last-message",
                "reply.txt",
                &prompt,
            ]);
        }
        Component::Claude => {
            cmd.args([
                "-p",
                &prompt,
                "--output-format",
                "text",
                "--tools",
                "",
                "--no-session-persistence",
                "--strict-mcp-config",
            ]);
        }
        Component::Agy => {
            cmd.env("GEMINI_CLI_TRUST_WORKSPACE", "true");
            cmd.args([
                "-p",
                &prompt,
                "--output-format",
                "json",
                "--print-timeout",
                "75s",
            ]);
        }
        _ => return Err("unavailable"),
    }
    cmd.current_dir(dir.path())
        .env_remove("TOKEN_MATRIX_API_KEY")
        .kill_on_drop(true)
        .stdin(std::process::Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    let out = tokio::time::timeout(Duration::from_secs(90), cmd.output())
        .await
        .map_err(|_| "probeTimeout")?
        .map_err(|_| "clientExit")?;
    if !out.status.success() {
        if c == Component::Agy && serde_json::from_slice::<Value>(&out.stdout)
            .is_ok_and(|doc| doc["finished_reason"] == "print_timeout") {
            return Err("probeTimeout");
        }
        return Err("clientExit");
    }
    let reply = if c == Component::Codex {
        fs::read_to_string(dir.path().join("reply.txt")).map_err(|_| "probeResponse")?
    } else if c == Component::Agy {
        let doc: Value = serde_json::from_slice(&out.stdout).map_err(|_| "probeResponse")?;
        doc["response"]
            .as_str()
            .filter(|_| doc["error"].is_null())
            .ok_or("probeResponse")?
            .into()
    } else {
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    if reply.trim() == challenge {
        Ok(())
    } else {
        Err("probeResponse")
    }
}

fn check_live_config(c: Component, key: &str) -> Result<()> {
    let home = std::env::home_dir().ok_or("configConflict")?;
    let config_dir = |name: &str, folder: &str| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(folder))
    };
    let json_file = |p: PathBuf| -> Result<Value> {
        let file = fs::File::open(p).map_err(|_| "configConflict")?;
        if file.metadata().map_err(|_| "configConflict")?.len() > 8 * 1024 * 1024 {
            return Err("configConflict");
        }
        serde_json::from_reader(file).map_err(|_| "configConflict")
    };
    let valid = match c {
        Component::Claude => {
            let doc = json_file(config_dir("CLAUDE_CONFIG_DIR", ".claude").join("settings.json"))?;
            doc["env"]["ANTHROPIC_AUTH_TOKEN"] == key
                && doc["env"]["ANTHROPIC_BASE_URL"]
                    .as_str()
                    .is_some_and(pi::trusted_gateway)
        }
        Component::Agy => {
            let doc = json_file(home.join(".gemini/config/config.json"))?;
            doc["gateway"]["enabled"] == true
                && doc["gateway"]["apiKey"] == key
                && doc["gateway"]["url"]
                    .as_str()
                    .is_some_and(pi::trusted_gateway)
        }
        Component::Codex => {
            let dir = config_dir("CODEX_HOME", ".codex");
            codex_gateway_is_trusted(&dir.join("config.toml"))?
        }
        _ => false,
    };
    if valid { Ok(()) } else { Err("configConflict") }
}

fn codex_gateway_is_trusted(path: &Path) -> Result<bool> {
    let raw = fs::read_to_string(path).map_err(|_| "configConflict")?;
    let doc = raw
        .parse::<toml_edit::DocumentMut>()
        .map_err(|_| "configConflict")?;
    let active = doc
        .get("model_provider")
        .and_then(|v| v.as_str())
        .ok_or("configConflict")?;
    Ok(doc
        .get("model_providers")
        .and_then(|v| v.get(active))
        .and_then(|v| v.get("base_url"))
        .and_then(|v| v.as_str())
        .is_some_and(pi::trusted_gateway))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "手动在本机使用已保存的 Key 和工作区 Skill 验收套件"]
    async fn live_local_suite_with_saved_connection() {
        let mode = std::env::var("AGENT_INIT_LOCAL_SUITE").expect("选择 plan、install、resume 或 verify");
        assert!(matches!(mode.as_str(), "plan" | "install" | "resume" | "verify"));
        assert!(cfg!(feature = "local-skills"));
        let data = PathBuf::from(std::env::var_os("APPDATA").unwrap()).join("com.agentinit.app");
        let resources = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources");
        let setup = Setup::new(data, resources).unwrap();
        let plan = connect(&setup, None).await.expect("用已保存的 Key 获取安装计划");
        let rows = plan["rows"].as_array().expect("缺少连接或安装计划");
        assert!(rows.len() >= 3);
        for row in rows { println!("计划 {} {}", row["id"], row["status"]); }
        if mode == "plan" { return; }
        if mode == "verify" {
            let key = load_connection().unwrap().unwrap();
            let mut failures = Vec::new();
            for row in rows {
                let component: Component = serde_json::from_value(row["id"].clone()).unwrap();
                let receipt = receipt(&setup.root, component).unwrap().unwrap();
                receipt.validate(component).unwrap();
                if component.agent().is_some() {
                    let result = match check_live_config(component, &key) {
                        Ok(()) => probe(component, &receipt.entry).await,
                        Err(code) => Err(code),
                    };
                    println!("连接 {} {:?}", component.id(), result);
                    if let Err(code) = result { failures.push((component.id(), code)); }
                }
            }
            assert!(failures.is_empty(), "{failures:?}");
            return;
        }
        if mode == "install" { assert!(rows.iter().all(|row| row["status"] == "pending")); }
        let result = run(&setup, false).await.unwrap();
        for row in result["rows"].as_array().unwrap() {
            println!("安装 {} {} {}", row["id"], row["status"], row["message"]);
            assert!(matches!(row["status"].as_str(), Some("ready" | "prepared")));
        }
    }

    #[tokio::test]
    #[ignore = "显式设置 AGENT_INIT_INSTALL_ORCA=1 后使用本机授权安装并验证 Orca"]
    async fn live_orca_install_with_saved_connection() {
        if std::env::var("AGENT_INIT_INSTALL_ORCA").as_deref() != Ok("1") {
            return;
        }
        let resources = std::env::current_exe().unwrap();
        let data = PathBuf::from(std::env::var_os("APPDATA").unwrap()).join("com.agentinit.app");
        let setup = Setup::new(data, resources.parent().unwrap().parent().unwrap().into()).unwrap();
        let key = load_connection().unwrap().unwrap();
        let progress = Progress::new(&setup, Component::Orca);
        assert!(
            prepare(&setup, super::super::catalog::LOCAL_SUITE, Component::Orca, Component::Codex, &key, &progress)
                .await
                .unwrap()
        );
        receipt(&setup.root, Component::Orca)
            .unwrap()
            .unwrap()
            .validate(Component::Orca)
            .unwrap();
    }
    #[tokio::test]
    #[ignore = "需要已准备的官方 Pi 和 Node"]
    async fn bundled_pi_reports_component_activity_and_receipt() {
        use tokio::io::{AsyncBufReadExt, BufReader};
        let dir = tempfile::tempdir().unwrap();
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/pi-clients.mjs");
        let key = "suite-fixture-key";
        let mut server = tokio::process::Command::new("node")
            .arg(fixture)
            .arg("serve")
            .arg(dir.path())
            .arg("suite")
            .env("TOKEN_MATRIX_API_KEY", key)
            .stdout(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut url = String::new();
        BufReader::new(server.stdout.take().unwrap())
            .read_line(&mut url)
            .await
            .unwrap();
        let gateway = format!("{}/v1", url.trim());
        let model = "gpt-pi";
        let api = "openai-completions";
        let models = serde_json::from_value(json!({
            "group":{"family":"gpt","familyName":"GPT","tools":["Codex"]},"candidates":[],
            "startup":[{"model":"gpt-unavailable","api":api,"source":"fixture"},{"model":model,"api":api,"source":"fixture"}]
        })).unwrap();
        let progress = Progress {
            id: "suite-fixture".into(),
            local_action_started: false.into(),
            component: Component::Orca,
            state: Arc::default(),
            log: Arc::new(Diagnostics::new(dir.path())),
        };
        assert!(progress.can_switch_model("piInference"));
        assert!(!progress.can_switch_model("probeQuota"));
        assert!(!progress.can_switch_model("terminalEntry"));
        assert!(!progress.can_switch_model("upgradeRequired"));
        let binary = pi::binary_path(&Path::new(env!("CARGO_MANIFEST_DIR")).join("resources"));
        let (selected, _workspace, result) = tokio::time::timeout(
            Duration::from_secs(50),
            run_component_skill(
                &binary,
                super::super::catalog::LOCAL_SUITE,
                dir.path(),
                Component::Orca,
                &models,
                key,
                &progress,
                |_| Ok(&gateway),
            ),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(selected.model, model);
        server.kill().await.unwrap();
        assert_eq!(result["version"], "1.2.3");
        assert!(!progress.can_switch_model("piInference"));
        let events = progress
            .state
            .lock()
            .unwrap()
            .events
            .iter()
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        assert!(events.contains("读取实际版本 · 完成"));
        assert!(events.contains("切换到下一授权模型"));
        assert!(events.contains("模型请求重试"));
        assert!(events.contains("HTTP 429"));
        assert!(!events.contains("private-retry-fixture"));
        assert!(!events.contains(key));
        let logs = progress.log.report(key);
        for expected in [
            "[skill.input]",
            "[skill.llm]",
            "[skill.tool]",
            "[skill.output]",
            "[skill.result]",
            "调用#3，run_command 返回，标准输出=\"v",
            "private-retry-fixture",
        ] {
            assert!(logs.contains(expected), "缺少套件诊断记录 {expected}");
        }
        assert!(!logs.contains(key));
    }
    #[test]
    fn plan_requires_matching_family_and_tool_and_deduplicates() {
        let family = |id: &str, tool: &str| models::ModelFamily {
            family: id.into(),
            family_name: id.into(),
            tools: vec![tool.into()],
        };
        let ids: Vec<_> = plan(&[
            family("gpt", "Other"),
            family("gemini", "Antigravity CLI"),
            family("gemini", "antigravity cli"),
            family("claude", "Claude Code"),
        ])
        .into_iter()
        .map(Component::id)
        .collect();
        assert_eq!(ids, ["ccswitch", "orca", "claude", "agy"]);
        assert!(plan(&[family("gpt", "Other")]).is_empty());
    }
    #[test]
    fn import_parameters_round_trip_without_query_injection() {
        for c in [Component::Codex, Component::Claude, Component::Agy] {
            let link = import_link(c, "example#&app=test+%", "model/v1").unwrap();
            let params: std::collections::HashMap<_, _> = link.query_pairs().collect();
            assert_eq!(params["app"], c.id());
            assert_eq!(params["apiKey"], "example#&app=test+%");
            assert_eq!(params["model"], "model/v1");
            assert_eq!(params["enabled"], "true");
        }
    }
    #[test]
    fn desktop_version_floor_applies_to_new_and_saved_entries_without_a_ceiling() {
        use sha2::{Digest, Sha256};
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("gui");
        fs::write(&program, b"gui").unwrap();
        let mut receipt: Receipt = serde_json::from_value(json!({
            "entry": {"program":program, "desktop":true, "model":"", "hashes":[format!("{:x}",Sha256::digest(b"gui"))]},
            "submitted":false
        })).unwrap();
        for (c, low, min) in [
            (Component::Ccswitch, "4.0.49", "4.0.50"),
            (Component::Orca, "1.4.297", "1.4.298"),
        ] {
            for (value, expected) in [
                (None, Err("clientVersionFailed")),
                (Some("unknown"), Err("clientVersionFailed")),
                (Some(low), Err("upgradeRequired")),
                (Some(&format!("{min}-rc.1")), Err("upgradeRequired")),
                (Some(min), Ok(())),
                (Some(&format!("v{min}+build.1")), Ok(())),
                (Some("20.0.0"), Ok(())),
            ] {
                assert_eq!(c.check_version(value), expected);
                receipt.entry.version = value.map(str::to_owned);
                assert_eq!(receipt.validate(c), expected);
            }
        }
    }
    #[test]
    fn installers_and_generic_shells_are_not_launch_entries() {
        assert!(validate_name(Component::Orca, Path::new("orca-windows-setup.exe"), None).is_err());
        assert!(validate_name(Component::Ccswitch, Path::new("powershell.exe"), None).is_err());
        assert!(validate_name(Component::Agy, Path::new("agy.exe"), None).is_ok());
    }
}
