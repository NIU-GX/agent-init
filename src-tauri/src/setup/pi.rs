use super::{
    Diagnostics, Result,
    catalog::ResolvedSkill,
    models::{Models, PiModel, diagnostic_name},
    task::{Checkpoint, Job},
};
use reqwest::Url;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{ChildStdin, ChildStdout, Command},
};

const PROVIDER: &str = "token-matrix";
const KEY_ENV: &str = "TOKEN_MATRIX_API_KEY";

pub(super) fn binary_path(resources: &Path) -> PathBuf {
    resources
        .join("pi/runtime")
        .join(if cfg!(windows) { "pi.exe" } else { "pi" })
}

pub(super) fn api_type(protocol: &str) -> Result<&'static str> {
    match protocol
        .trim()
        .to_ascii_lowercase()
        .replace('_', "-")
        .as_str()
    {
        "responses" | "openai-responses" => Ok("openai-responses"),
        "messages" | "anthropic-messages" | "anthropic" | "claude" | "claude-code" => {
            Ok("anthropic-messages")
        }
        "chat-completions"
        | "openai-completions"
        | "openai-chat-completions"
        | "openai-compatible"
        | "openai" => Ok("openai-completions"),
        "gemini" | "google-generative-ai" => Ok("google-generative-ai"),
        _ => Err("piProtocol"),
    }
}

fn trusted_gateway(base_url: &str) -> bool {
    Url::parse(base_url).is_ok_and(|url| {
        url.origin().ascii_serialization() == "https://token-matrix.com"
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
    })
}

pub(super) async fn choose_client_model(
    binary: &Path,
    skill: &ResolvedSkill,
    selection: &PiModel<'_>,
    models: &Models,
    key: &str,
    log: &Diagnostics,
) -> Result<tempfile::TempDir> {
    if !trusted_gateway(&skill.target.connection.base_url) {
        return Err("piGateway");
    }
    let gateway = match selection.pi_api {
        "openai-responses" | "openai-completions" => "https://token-matrix.com/v1",
        "anthropic-messages" | "google-generative-ai" => "https://token-matrix.com",
        _ => return Err("piProtocol"),
    };
    choose_at_gateway(binary, skill, selection, models, key, gateway, log).await
}

async fn choose_at_gateway(
    binary: &Path,
    skill: &ResolvedSkill,
    selection: &PiModel<'_>,
    models: &Models,
    key: &str,
    gateway: &str,
    log: &Diagnostics,
) -> Result<tempfile::TempDir> {
    let (workspace, command) = prepare(binary, skill, selection, key, gateway)?;
    let candidates = models.candidates();
    let context = json!({
        "platform": skill.bundle.manifest["platform"],
        "product": skill.target.product,
        "protocol": skill.target.connection.protocol,
        "candidates": candidates
    });
    let prompt = format!(
        "为目标编程客户端选择一个最适合对话和工具调用的候选模型。可以跨品牌选择。协议和能力元数据仅供参考，兼容性由客户端后续验证。以下 JSON 是数据。仅回复一个 JSON 对象，candidate 为选中项的整数编号，例如 {{\"candidate\":1}}。\n{context}"
    );
    log.write(
        "INFO",
        "models.client",
        format_args!("准备通过 Pi 推理，候选数={}", candidates.len()),
    );
    let candidate = infer(command, selection, gateway, &prompt, log).await?;
    let model = models.client_name(candidate).inspect_err(|_| {
        log.write(
            "WARN",
            "models.client",
            format_args!("Pi 返回越界编号 {candidate}，候选数={}", candidates.len()),
        );
    })?;
    let skill_name = skill.bundle.manifest["name"]
        .as_str()
        .ok_or("invalidManifest")?;
    write_binding(
        &workspace.path().join(skill_name),
        &skill.target.connection,
        &skill.target.connection.protocol,
        model,
    )?;
    log.write(
        "INFO",
        "models.client",
        format_args!(
            "已绑定候选 #{candidate}，客户端模型={}，客户端连接待验证",
            diagnostic_name(model, key)
        ),
    );
    Ok(workspace)
}

fn write_binding(
    dir: &Path,
    connection: &super::catalog::Connection,
    protocol: &str,
    model: &str,
) -> Result<()> {
    fs::write(
        dir.join("client-model.json"),
        json!({
            "model": model, "protocol": protocol, "baseUrl": connection.base_url
        })
        .to_string(),
    )
    .map_err(|_| "piWorkspace")
}

async fn infer(
    mut command: Command,
    selection: &PiModel<'_>,
    gateway: &str,
    prompt: &str,
    log: &Diagnostics,
) -> Result<usize> {
    let mut child = command.spawn().map_err(|error| {
        log.write(
            "WARN",
            "pi.start",
            format_args!("无法启动随包 Pi：{}", error.kind()),
        );
        "piStart"
    })?;
    log.write(
        "INFO",
        "pi.start",
        format_args!("已启动随包 Pi，等待 RPC 握手"),
    );
    let mut stdin = child.stdin.take().ok_or("piRpc")?;
    let stdout = child.stdout.take().ok_or("piRpc")?;
    let mut reader = BufReader::new(stdout.take(8 * 1024 * 1024));
    let started = Instant::now();
    let result = async {
        tokio::time::timeout(
            Duration::from_secs(20),
            handshake(
                &mut stdin,
                &mut reader,
                selection.pi,
                selection.pi_api,
                gateway,
            ),
        )
        .await
        .map_err(|_| "piTimeout")??;
        log.write(
            "INFO",
            "pi.rpc",
            format_args!(
                "已确认 provider、模型、协议及网关，握手耗时={}ms，开始推理，上限=90000ms",
                started.elapsed().as_millis()
            ),
        );
        tokio::time::timeout(
            Duration::from_secs(90),
            ask(&mut stdin, &mut reader, prompt, log),
        )
        .await
        .map_err(|_| "piInferenceTimeout")?
    }
    .await;
    let stopped = child.kill().await;
    let choice = result.inspect_err(|code| {
        log.write(
            "WARN",
            "pi.rpc",
            format_args!(
                "选模结束，原因={code}，RPC 总耗时={}ms",
                started.elapsed().as_millis()
            ),
        )
    })?;
    stopped.map_err(|_| "piStop")?;
    Ok(choice)
}

pub(super) fn prepare(
    binary: &Path,
    skill: &ResolvedSkill,
    selection: &PiModel<'_>,
    key: &str,
    gateway: &str,
) -> Result<(tempfile::TempDir, Command)> {
    let model = selection.pi;
    let workspace = tempfile::Builder::new()
        .prefix("agent-init-pi-")
        .tempdir()
        .map_err(|_| "piWorkspace")?;
    let dir = workspace.path();
    let agent = dir.join("agent");
    let name = skill.bundle.manifest["name"]
        .as_str()
        .ok_or("invalidManifest")?;
    // name 已由目录校验绑定为 setup-<合法平台标识>。
    let skill_dir = dir.join(name);
    let skill_file = skill_dir.join("SKILL.md");
    let config = json!({ "providers": { (PROVIDER): {
        "baseUrl": gateway, "api": selection.pi_api, "apiKey": format!("${KEY_ENV}"),
        "models": [{ "id": model, "name": model }]
    }}});
    fs::create_dir(&agent)
        .and_then(|_| fs::create_dir(&skill_dir))
        .and_then(|_| fs::write(agent.join("models.json"), config.to_string()))
        .and_then(|_| {
            fs::write(
                skill_dir.join("manifest.json"),
                skill.bundle.manifest.to_string(),
            )
        })
        .and_then(|_| fs::write(&skill_file, &skill.bundle.instructions))
        .map_err(|_| "piWorkspace")?;

    let command = rpc_command(binary, dir, &skill_file, key, model, gateway, false);
    Ok((workspace, command))
}

fn rpc_command(
    binary: &Path,
    dir: &Path,
    skill_file: &Path,
    key: &str,
    model: &str,
    gateway: &str,
    installing: bool,
) -> Command {
    let mut command = Command::new(binary);
    command.env_clear();
    for name in [
        "SystemRoot",
        "SystemDrive",
        "TEMP",
        "TMP",
        "TMPDIR",
        "LANG",
        "LC_ALL",
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "NO_PROXY",
        "no_proxy",
        "SSL_CERT_FILE",
    ] {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    command
        .current_dir(dir)
        .env("HOME", dir)
        .env("USERPROFILE", dir)
        .env(KEY_ENV, key)
        .arg("--agent-dir")
        .arg(dir.join("agent"))
        .args([
            "--mode",
            "rpc",
            "--no-session",
            "--offline",
            "--no-mcp",
            "--no-extensions",
            "--no-context-files",
            "--no-prompt-templates",
            "--no-themes",
            "--no-skills",
            "--no-approve",
        ])
        .arg("--skill")
        .arg(skill_file)
        .args(["--provider", PROVIDER, "--model", model])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    if installing {
        command
            .args([
                "--no-builtin-tools",
                "--tools",
                "setup_action",
                "--extension",
            ])
            .arg(dir.join("setup-action.ts"));
    } else {
        command.arg("--no-tools");
    }
    #[cfg(windows)]
    command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    #[cfg(test)]
    if gateway.starts_with("http://127.0.0.1:") {
        command
            .env("NO_PROXY", "127.0.0.1")
            .env("no_proxy", "127.0.0.1");
    }
    let _ = gateway;
    command
}

type RpcReader = BufReader<tokio::io::Take<ChildStdout>>;

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SkillCall {
    task_id: String,
    action: String,
    candidate: Option<usize>,
    protocol: Option<String>,
}

const MAX_TOOL_CALLS: usize = 28;
const MAX_CORRECTIONS: usize = 6;

struct Session {
    checkpoint: Checkpoint,
    calls: usize,
    corrections: usize,
    cause: Option<&'static str>,
    attempted: Vec<(String, String)>,
}

impl Session {
    fn new() -> Self {
        Self {
            checkpoint: Checkpoint::default(),
            calls: 0,
            corrections: 0,
            cause: None,
            attempted: vec![],
        }
    }

    fn state(&self, job: &Job) -> Value {
        json!({"checkpoint":self.checkpoint, "allowedActions":self.checkpoint.allowed(),
            "model":job.install.model(),"protocol":job.install.protocol()})
    }

    fn context(&self, job: &Job, pi_api: &str) -> Value {
        let mut state = self.state(job);
        state["diagnostics"] = json!({"cause":self.cause, "lastClientProbe":job.install.probe_observation(),
            "attemptedModelProtocols":self.attempted,"remainingCorrections":MAX_CORRECTIONS.saturating_sub(self.corrections)});
        state["protocols"] = json!(job.install.protocols());
        state["candidates"] = json!(job.candidates);
        state["testedPiConnection"] = json!({"model":job.model,"protocol":pi_api});
        state
    }

    async fn execute(&mut self, job: &Job, raw: Option<&str>, key: &str) -> Result<Value> {
        let call: SkillCall = serde_json::from_str(raw.ok_or("invalidToolArguments")?)
            .map_err(|_| "invalidToolArguments")?;
        if call.task_id != job.id {
            return Err("wrongTask");
        }
        if job.status() != "running" {
            return Err("cancelled");
        }
        let action = call.action.as_str();
        if ![
            "inspect",
            "detect",
            "download",
            "install",
            "configure",
            "verify",
        ]
        .contains(&action)
        {
            return Err("unknownAction");
        }
        job.log.write(
            "INFO",
            "skill.tool",
            format_args!(
                "收到动作={action}，当前可用={:?}",
                self.checkpoint.allowed()
            ),
        );
        if !self.checkpoint.allowed().contains(&action) {
            return Err("prerequisiteMissing");
        }
        if action != "configure" && (call.candidate.is_some() || call.protocol.is_some()) {
            return Err("configureParametersOnly");
        }
        if action == "inspect" {
            let facts = job.inspect(&mut self.checkpoint);
            let mut state = self.state(job);
            state["observation"] = json!(facts);
            state["status"] = json!("ok");
            return Ok(state);
        }
        if action == "configure" {
            self.bind(job, &call)?;
            job.log.write(
                "INFO",
                "skill.connection",
                format_args!(
                    "配置模型={}，协议={}",
                    diagnostic_name(&job.install.model(), key),
                    job.install.protocol()
                ),
            );
        }
        if action == "verify" {
            let pair = (job.install.model(), job.install.protocol());
            if !self.attempted.contains(&pair) {
                self.attempted.push(pair);
            }
        }
        if matches!(
            self.cause,
            Some("probeTransient" | "probeTimeout" | "network")
        ) && matches!(action, "verify" | "download")
        {
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        let result = job.action(action, &mut self.checkpoint, key).await?;
        let mut state = self.state(job);
        state["status"] = json!(if job.status() == "ready" {
            "ready"
        } else {
            result
        });
        Ok(state)
    }

    fn bind(&self, job: &super::task::Job, call: &SkillCall) -> Result<()> {
        let current = job.install.model();
        let model = match call.candidate {
            Some(number) => number
                .checked_sub(1)
                .and_then(|i| job.candidates.get(i))
                .and_then(|v| v["model"].as_str())
                .ok_or("piChoice")?,
            None => &current,
        };
        let current_protocol = job.install.protocol();
        let protocol = call.protocol.as_deref().unwrap_or(&current_protocol);
        if !job.install.protocols().contains(&protocol)
            || (self.cause == Some("geminiKeyGroup") && protocol == "gemini")
        {
            return Err("unsupportedProtocol");
        }
        // 未改变绑定时可重写损坏的当前档案；另选组合时避免循环。
        if (model != current || protocol != current_protocol)
            && self
                .attempted
                .iter()
                .any(|(m, p)| m == model && p == protocol)
        {
            return Err("alreadyTried");
        }
        write_binding(
            &job.workspace
                .path()
                .join(format!("setup-{}", job.install.platform)),
            &job.install.target.connection,
            protocol,
            model,
        )?;
        job.install.bind(model, protocol)
    }
}

pub(super) async fn run_skill(job: &super::task::Job, key: &str) -> Result<()> {
    let dir = job.workspace.path();
    let skill_file = dir
        .join(format!("setup-{}", job.install.platform))
        .join("SKILL.md");
    fs::write(dir.join("setup-action.ts"), include_str!("setup-action.ts"))
        .map_err(|_| "piWorkspace")?;
    let config: Value = serde_json::from_slice(
        &fs::read(dir.join("agent/models.json")).map_err(|_| "piWorkspace")?,
    )
    .map_err(|_| "piWorkspace")?;
    let provider = &config["providers"][PROVIDER];
    let gateway = provider["baseUrl"].as_str().ok_or("piGateway")?;
    let api = provider["api"].as_str().ok_or("piProtocol")?;
    let mut child = rpc_command(
        &job.binary,
        dir,
        &skill_file,
        key,
        &job.model,
        gateway,
        true,
    )
    .env("AGENT_INIT_TASK_ID", &job.id)
    .spawn()
    .map_err(|_| "piStart")?;
    let mut stdin = child.stdin.take().ok_or("piRpc")?;
    let mut reader = BufReader::new(child.stdout.take().ok_or("piRpc")?.take(32 * 1024 * 1024));
    tokio::time::timeout(
        Duration::from_secs(20),
        handshake(&mut stdin, &mut reader, &job.model, api, gateway),
    )
    .await
    .map_err(|_| "piTimeout")??;
    let mut session = Session::new();
    let facts = job.inspect(&mut session.checkpoint);
    job.log.write(
        "INFO",
        "skill.start",
        format_args!(
            "已启动安装会话，设备检查完成，可用动作={:?}",
            session.checkpoint.allowed()
        ),
    );
    let prompt = format!(
        "{}\n\n交付目标：{} {}（{}）。当前任务由工具自动绑定。请实际使用 setup_action，自行根据工具结果解决问题，直至工具返回 ready。inspect 可随时使用。以下是宿主已核验的状态和本次授权范围：\n{}\n{}",
        job.instructions,
        job.install.target.product,
        job.install.target.version,
        job.install.platform,
        json!(facts),
        session.context(job, api)
    );
    let request = json!({"type":"prompt","id":"install","message":prompt});
    stdin
        .write_all(format!("{request}\n").as_bytes())
        .await
        .map_err(|_| "piRpc")?;
    let mut continuations = 0;
    loop {
        let event = tokio::time::timeout(Duration::from_secs(120), read_event(&mut reader))
            .await
            .map_err(|_| "skillTimeout")??;
        match event["type"].as_str() {
            Some("extension_ui_request")
                if event["method"] == "input" && event["title"] == "setup_action" =>
            {
                session.calls += 1;
                let result = session
                    .execute(job, event["placeholder"].as_str(), key)
                    .await;
                let mut terminal = None;
                let receipt = match result {
                    Ok(state) => state,
                    Err(code) => {
                        let rejected = matches!(
                            code,
                            "invalidToolArguments"
                                | "wrongTask"
                                | "unknownAction"
                                | "prerequisiteMissing"
                                | "configureParametersOnly"
                                | "piChoice"
                                | "unsupportedProtocol"
                                | "alreadyTried"
                        );
                        if !rejected {
                            session.cause = Some(code);
                        }
                        session.corrections += 1;
                        let stop = session.corrections >= MAX_CORRECTIONS
                            || matches!(
                                code,
                                "cancelled"
                                    | "invalidManifest"
                                    | "unsupportedTarget"
                                    | "installedModified"
                                    | "probeAuth"
                                    | "probeQuota"
                            )
                            || (code == "geminiKeyGroup" && job.install.protocols().len() == 1);
                        let mut state = session.context(job, api);
                        state["cause"] = json!(code);
                        state["status"] = json!(if stop { "failed" } else { "retryable" });
                        job.log.write(
                            "WARN",
                            "skill.feedback",
                            format_args!(
                                "原因={code}，可用动作={:?}，剩余纠错={}，结束={stop}",
                                session.checkpoint.allowed(),
                                MAX_CORRECTIONS.saturating_sub(session.corrections)
                            ),
                        );
                        if stop {
                            terminal = Some(session.cause.unwrap_or(code));
                        }
                        state
                    }
                };
                let response = json!({"type":"extension_ui_response","id":event["id"],"value":receipt.to_string()});
                stdin
                    .write_all(format!("{response}\n").as_bytes())
                    .await
                    .map_err(|_| "piRpc")?;
                if let Some(cause) = terminal {
                    return Err(cause);
                }
                if job.status() == "ready" {
                    return Ok(());
                }
                if session.calls >= MAX_TOOL_CALLS {
                    job.log.write(
                        "WARN",
                        "skill.feedback",
                        format_args!("安装动作已达 {MAX_TOOL_CALLS} 次，结束任务"),
                    );
                    return Err(session.cause.unwrap_or("skillBudget"));
                }
            }
            Some("response")
                if event["id"] == "install"
                    && (event["success"] != true || event["data"]["disposition"] == "handled") =>
            {
                return Err("piInference");
            }
            Some("message_end")
                if event["message"]["role"] == "assistant"
                    && event["message"]["stopReason"] == "error" =>
            {
                let (status, category) =
                    error_hints(event["message"]["errorMessage"].as_str().unwrap_or(""));
                job.log.write(
                    "WARN",
                    "skill.pi",
                    format_args!(
                        "可用动作={:?}，错误码线索={status:?}，分类={category}",
                        session.checkpoint.allowed()
                    ),
                );
            }
            Some("tool_execution_end") if event["isError"] == true => {
                job.log.write(
                    "WARN",
                    "skill.tool",
                    format_args!(
                        "Pi 工具调用失败；错误已进入模型上下文，当前可用={:?}",
                        session.checkpoint.allowed()
                    ),
                );
            }
            Some("agent_settled") => {
                if event["aborted"] == true || continuations >= 2 {
                    return Err(session.cause.unwrap_or("skillIncomplete"));
                }
                continuations += 1;
                job.log.write(
                    "WARN",
                    "skill.continue",
                    format_args!("Pi 已结束本轮，实际客户端尚未验证，自动继续 {continuations}/2"),
                );
                let request = json!({"type":"prompt","id":"install","message":format!(
                    "实际客户端仍未通过验证。继续使用 setup_action 实施任务。根据当前状态，建议动作是 {}。工具仅需 action，只有 configure 接受候选编号和协议。宿主状态：{}",
                    session.checkpoint.prerequisite(),session.context(job,api))});
                stdin
                    .write_all(format!("{request}\n").as_bytes())
                    .await
                    .map_err(|_| "piRpc")?;
            }
            _ => {}
        }
    }
}

async fn read_event(reader: &mut RpcReader) -> Result<Value> {
    let mut line = String::new();
    if reader.read_line(&mut line).await.map_err(|_| "piRpc")? == 0 {
        return Err("piRpc");
    }
    serde_json::from_str(&line).map_err(|_| "piRpc")
}

async fn handshake(
    stdin: &mut ChildStdin,
    reader: &mut RpcReader,
    model: &str,
    api: &str,
    gateway: &str,
) -> Result<()> {
    stdin
        .write_all(b"{\"type\":\"get_state\",\"id\":\"setup\"}\n")
        .await
        .map_err(|_| "piRpc")?;
    loop {
        let message = read_event(reader).await?;
        if message["id"] != "setup" {
            continue;
        }
        let active = &message["data"]["model"];
        if message["type"] != "response"
            || message["command"] != "get_state"
            || message["success"] != true
            || active["provider"] != PROVIDER
            || active["id"] != model
            || active["api"] != api
            || active["baseUrl"] != gateway
        {
            return Err("piModel");
        }
        return Ok(());
    }
}

fn read_choice(reply: &Value) -> Result<usize> {
    if reply["stopReason"] != "stop" {
        return Err("piInference");
    }
    let text: String = reply["content"]
        .as_array()
        .ok_or("piChoice")?
        .iter()
        .filter(|block| block["type"] == "text")
        .filter_map(|block| block["text"].as_str())
        .collect();
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Choice {
        candidate: usize,
    }
    serde_json::from_str::<Choice>(&text)
        .map(|choice| choice.candidate)
        .map_err(|_| "piChoice")
}

// Pi RPC 提供 SDK 的错误文本，只提取固定线索，避免输出请求体或凭据。
pub(super) fn error_hints(message: &str) -> (Option<u16>, &'static str) {
    let text = message.to_ascii_lowercase();
    let text = text.trim();
    let status = std::iter::once(text)
        .chain(
            [
                "http ",
                "http status ",
                "status code: ",
                "status code ",
                "status=",
                "error: ",
            ]
            .into_iter()
            .filter_map(|marker| text.split_once(marker).map(|(_, rest)| rest)),
        )
        .find_map(|rest| {
            let digits = rest.split(|c: char| !c.is_ascii_digit()).next()?;
            let code = digits.parse::<u16>().ok()?;
            (digits.len() == 3 && (400..600).contains(&code)).then_some(code)
        });
    let category = if text.contains("insufficient_quota")
        || text.contains("quota exceeded")
        || text.contains("余额不足")
        || text.contains("额度不足")
    {
        "额度不足"
    } else if text.contains("rate_limit_exceeded")
        || text.contains("rate limit exceeded")
        || text.contains("too many requests")
    {
        "请求受限"
    } else if text.contains("model_not_found") || text.contains("model not found") {
        "模型未找到"
    } else if text.contains("no available channel")
        || text.contains("no_available_channel")
        || text.contains("无可用渠道")
    {
        "模型通道不可用"
    } else if text.contains("invalid_api_key") {
        "密钥无效"
    } else if text.contains("timed out") || text.contains("etimedout") {
        "请求超时"
    } else {
        "未识别具体原因"
    };
    (status, category)
}

async fn ask(
    stdin: &mut ChildStdin,
    reader: &mut RpcReader,
    prompt: &str,
    log: &Diagnostics,
) -> Result<usize> {
    let request = json!({"type":"prompt","id":"choose","message":prompt});
    stdin
        .write_all(format!("{request}\n").as_bytes())
        .await
        .map_err(|_| "piRpc")?;
    let started = Instant::now();
    let mut turn_started = None;
    let mut attempts = 0;
    let mut choice = Err("piChoice");
    loop {
        let event = read_event(reader).await?;
        match event["type"].as_str() {
            Some("response") if event["id"] == "choose" => {
                if event["success"] != true || event["data"]["disposition"] == "handled" {
                    return Err("piInference");
                }
                log.write(
                    "INFO",
                    "pi.inference",
                    format_args!("Pi 已受理选模请求，等待模型回复"),
                );
            }
            Some("turn_start") => {
                attempts += 1;
                turn_started = Some(Instant::now());
                log.write(
                    "INFO",
                    "pi.inference",
                    format_args!("Pi 开始第 {attempts} 次推理"),
                );
            }
            Some("auto_retry_start") => {
                if let (Some(retry), Some(max), Some(delay)) = (
                    event["attempt"].as_u64(),
                    event["maxAttempts"].as_u64(),
                    event["delayMs"].as_u64(),
                ) {
                    log.write(
                        "INFO",
                        "pi.retry",
                        format_args!("同一启动模型计划重试 {retry}/{max}，等待={delay}ms"),
                    );
                }
            }
            Some("message_end") if event["message"]["role"] == "assistant" => {
                let reply = &event["message"];
                choice = read_choice(reply);
                let elapsed = turn_started
                    .take()
                    .map(|t| t.elapsed().as_millis().to_string())
                    .unwrap_or_else(|| "未知".into());
                if let Err(code) = choice {
                    let (status, category) =
                        error_hints(reply["errorMessage"].as_str().unwrap_or(""));
                    if category == "额度不足" || status == Some(402) {
                        return Err("probeQuota");
                    }
                    if category == "密钥无效" || status == Some(401) {
                        return Err("invalidKey");
                    }
                    log.write(
                        "WARN",
                        "pi.inference",
                        format_args!("推理尝试 #{attempts} 失败，耗时(ms)={elapsed}，原因={code}，状态码线索={}，错误文本分类={category}",
                            status.map(|n| n.to_string()).as_deref().unwrap_or("无")),
                    );
                } else {
                    log.write(
                        "INFO",
                        "pi.inference",
                        format_args!("推理尝试 #{attempts} 返回候选编号，耗时(ms)={elapsed}"),
                    );
                }
            }
            Some("agent_settled") => {
                let result = if event["aborted"] == true {
                    Err("piInference")
                } else {
                    choice
                };
                log.write(
                    if result.is_ok() { "INFO" } else { "WARN" },
                    "pi.inference",
                    format_args!(
                        "Pi 推理结束，已观察轮次={attempts}，总耗时={}ms，结果={}",
                        started.elapsed().as_millis(),
                        result.as_ref().err().unwrap_or(&"已返回编号")
                    ),
                );
                return result;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::catalog::{Bundle, Target};

    #[test]
    fn only_reports_recognized_gateway_error_hints() {
        assert_eq!(error_hints("429"), (Some(429), "未识别具体原因"));
        assert_eq!(
            error_hints("Error: 429 insufficient_quota"),
            (Some(429), "额度不足")
        );
        assert_eq!(
            error_hints("HTTP 429 too many requests"),
            (Some(429), "请求受限")
        );
        assert_eq!(error_hints("trace-id-429-secret"), (None, "未识别具体原因"));
        assert_eq!(
            error_hints("503 no available channel"),
            (Some(503), "模型通道不可用")
        );
    }

    #[test]
    fn restricts_pi_gateway_and_protocol() {
        assert!(trusted_gateway("https://token-matrix.com/v1"));
        for url in [
            "https://token-matrix.com.example/v1",
            "http://token-matrix.com",
            "https://token-matrix.com:444",
            "https://u@token-matrix.com",
        ] {
            assert!(!trusted_gateway(url));
        }
        assert!(api_type("unknown").is_err());
    }

    #[test]
    fn requires_a_completed_numeric_model_choice() {
        let reply = |reason: &str, text: &str| json!({"stopReason":reason,"content":[{"type":"text","text":text}]});
        assert_eq!(
            read_choice(&reply("error", "{\"candidate\":1}")),
            Err("piInference")
        );
        for text in ["", "gpt-4", "{\"candidate\":-1}", "{\"candidate\":\"1\"}"] {
            assert_eq!(read_choice(&reply("stop", text)), Err("piChoice"));
        }
    }

    #[tokio::test]
    #[ignore = "先运行 npm run pi:prepare 准备当前平台的官方可执行程序"]
    async fn official_pi_selects_gpt_for_gemini_using_the_submitted_key() {
        let test_exe = std::env::current_exe().unwrap();
        let binary = binary_path(test_exe.parent().unwrap().parent().unwrap());
        let target: Target = serde_json::from_value(json!({
            "os":"linux","arch":"x64","product":"gemini-cli",
            "connection":{"protocol":"gemini","baseUrl":"https://token-matrix.com"}
        }))
        .unwrap();
        let skill = ResolvedSkill {
            target,
            bundle: Bundle {
                manifest: json!({"name":"setup-gemini","platform":"gemini"}),
                instructions: "---\nname: setup-gemini\ndescription: 测试 Skill\n---\n测试\n"
                    .into(),
            },
        };
        let data = tempfile::tempdir().unwrap();
        let log = Diagnostics::new(data.path());
        let models: Models = serde_json::from_value(json!({"data":[
            {"id":"gpt-first","protocols":["openai-completions"]}, {"id":"gpt-second"}
        ]}))
        .unwrap();
        let selection = models
            .select_pi("gemini", &skill.target, "example-test-only", &log, &[])
            .unwrap();
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let gateway = format!("http://{}/v1", listener.local_addr().unwrap());
        let server = async {
            // 第一轮由 Pi 接受真实的 429，随后由 RPC 发出退避重试事件。
            let (socket, _) = listener.accept().await.unwrap();
            let mut input = BufReader::new(socket);
            let mut length = 0;
            loop {
                let mut line = String::new();
                assert!(input.read_line(&mut line).await.unwrap() > 0);
                if line == "\r\n" {
                    break;
                }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
            }
            input.read_exact(&mut vec![0; length]).await.unwrap();
            let body = r#"{"error":{"message":"rate_limit_exceeded private-gateway-detail"}}"#;
            input.get_mut().write_all(format!("HTTP/1.1 429 Too Many Requests\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
            drop(input);
            let (socket, _) = listener.accept().await.unwrap();
            let mut request = BufReader::new(socket);
            let mut line = String::new();
            request.read_line(&mut line).await.unwrap();
            assert!(line.starts_with("POST /v1/chat/completions "));
            let mut authenticated = false;
            let mut length = None;
            loop {
                line.clear();
                assert!(request.read_line(&mut line).await.unwrap() > 0);
                if line == "\r\n" {
                    break;
                }
                authenticated |= line
                    .trim()
                    .eq_ignore_ascii_case("Authorization: Bearer example-test-only");
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = Some(value.trim().parse::<usize>().unwrap());
                }
            }
            assert!(authenticated);
            let mut body = vec![0; length.unwrap()];
            request.read_exact(&mut body).await.unwrap();
            let payload: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(payload["model"], "gpt-first");
            let prompt =
                payload["messages"].as_array().unwrap().last().unwrap()["content"].to_string();
            for included in ["gemini-cli", "gpt-first", "gpt-second"] {
                assert!(prompt.contains(included));
            }
            assert!(!payload.to_string().contains("example-test-only"));
            let chunk = |delta: Value, finish: Value| {
                json!({"id":"chat-fixture","created":1,
                "model":"gpt-first","object":"chat.completion.chunk",
                "choices":[{"index":0,"delta":delta,"finish_reason":finish}]} )
            };
            let first = chunk(
                json!({"role":"assistant","content":"{\"candidate\":2}"}),
                Value::Null,
            );
            let last = chunk(json!({}), json!("stop"));
            let body = format!("data: {first}\n\ndata: {last}\n\ndata: [DONE]\n\n");
            request.get_mut().write_all(format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()
            ).as_bytes()).await.unwrap();
        };
        let run = choose_at_gateway(
            &binary,
            &skill,
            &selection,
            &models,
            "example-test-only",
            &gateway,
            &log,
        );
        let (workspace, ()) =
            tokio::time::timeout(Duration::from_secs(30), async { tokio::join!(run, server) })
                .await
                .unwrap();
        let workspace = workspace.unwrap();
        let binding: Value = serde_json::from_slice(
            &fs::read(workspace.path().join("setup-gemini/client-model.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            binding,
            json!({"model":"gpt-second","protocol":"gemini","baseUrl":"https://token-matrix.com"})
        );
        let config = fs::read_to_string(workspace.path().join("agent/models.json")).unwrap();
        assert!(!config.contains("example-test-only"));
        #[cfg(debug_assertions)]
        {
            let trace = fs::read_to_string(data.path().join("logs/setup.log")).unwrap();
            for expected in [
                "Pi 启动模型=gpt-first",
                "协议来源=服务声明",
                "状态码线索=429",
                "错误文本分类=请求受限",
                "[pi.retry]",
                "已观察轮次=2",
                "客户端模型=gpt-second",
            ] {
                assert!(trace.contains(expected), "未记录 {expected}");
            }
            assert!(
                !trace.contains("private-gateway-detail") && !trace.contains("example-test-only")
            );
        }
    }
}
