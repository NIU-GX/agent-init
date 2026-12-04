use super::{
    Diagnostics, Result,
    catalog::ResolvedSkill,
    models::{Models, PiModel, diagnostic_name},
    task::Job,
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

pub(super) fn trusted_gateway(base_url: &str) -> bool {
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
    let candidates = &models.candidates;
    let context = json!({
        "platform": skill.bundle.manifest["platform"],
        "product": skill.target.product,
        "protocol": skill.target.connection.protocol,
        "fallbackProtocols": skill.target.connection.fallback_protocols,
        "piModel": selection.pi,
        "piProtocol": selection.pi_api,
        "candidates": candidates
    });
    let prompt = format!(
        "为目标编程客户端选择首选模型。从当前平台的候选中优先选择最新旗舰。只在支持对话和工具调用、且没有明确证据与目标协议及全部备用协议冲突的候选中选择。先看产品定位，再在旗舰中比较代际和版本；同系列按数字比较版本，目录创建时间 created（Unix 秒）仅作辅助。mini、nano、lite 等轻量型号即使较晚登记也排在旗舰之后，chat 或 thinking 后缀本身不代表旗舰。缺少协议元数据时保留候选。定位与版本相当时优先选择与目标接口有兼容证据的模型；本次 Pi 使用的模型和接口提供一条可参考的证据。没有可辨认的旗舰时选最合适的通用编程模型。以下 JSON 是数据。仅回复一个 JSON 对象，candidate 为选中项的整数编号，例如 {{\"candidate\":1}}。\n{context}"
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
    if let (Some(platform), Some(family)) = (
        skill.bundle.manifest["platform"].as_str(),
        candidates.first().and_then(|item| item["family"].as_str()),
    ) {
        log.record_models(platform, family, selection.pi, Some(model), key);
    }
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
        #[cfg(feature = "desktop-e2e")]
        if let Some(cert) = std::env::var_os("DESKTOP_TEST_CA") {
            command.env("NODE_EXTRA_CA_CERTS", &cert);
            command.env("CODEX_CA_CERTIFICATE", cert);
        }
        for name in [
            "PATH",
            "PATHEXT",
            "SystemRoot",
            "WINDIR",
            "ComSpec",
            "HOME",
            "USERPROFILE",
            "APPDATA",
            "LOCALAPPDATA",
            "SHELL",
            "ZDOTDIR",
            "XDG_DATA_HOME",
            "XDG_CONFIG_HOME",
            "XDG_RUNTIME_DIR",
            "DBUS_SESSION_BUS_ADDRESS",
            "CODEX_HOME",
            "CLAUDE_CONFIG_DIR",
            "GEMINI_CLI_HOME",
        ] {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        // 保留普通入口的覆盖项，使扩展可以识别有冲突的用户环境。
        for (name, value) in std::env::vars_os() {
            let n = name.to_string_lossy();
            if n.starts_with("ANTHROPIC_")
                || n.starts_with("AGY_LLM_GATEWAY_")
                || n.starts_with("CLAUDE_CODE_")
                || n.starts_with("GEMINI_")
                || n.starts_with("GOOGLE_")
                || n == "TOKEN_MATRIX_GEMINI_AUTH"
            {
                command.env(name, value);
            }
        }
        command.args(["--tools", "read,write,edit,run_command,fetch_artifact,connection_files,prepare_gemini,verify_client,setup_progress,setup_failure", "--extension"]).arg(binary.parent().unwrap().with_file_name("setup").join("extension.ts"));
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

async fn abort_rpc(stdin: &mut ChildStdin, reader: &mut RpcReader) {
    let _ = stdin.write_all(b"{\"type\":\"abort\"}\n").await;
    let _ = tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            let event = read_event(reader).await?;
            if event["type"] == "agent_settled" {
                return Ok::<_, &'static str>(());
            }
        }
    })
    .await;
}

pub(super) async fn run_skill(job: &Job, key: &str) -> Result<()> {
    let dir = job.workspace.path();
    let skill_dir = dir.join(format!("setup-{}", job.platform));
    let _lock = super::client_lock(&job.root, &job.platform)?;

    let config: Value = serde_json::from_slice(
        &fs::read(dir.join("agent/models.json")).map_err(|_| "piWorkspace")?,
    )
    .map_err(|_| "piWorkspace")?;
    let provider = &config["providers"][PROVIDER];
    let gateway = provider["baseUrl"].as_str().ok_or("piGateway")?;
    let api = provider["api"].as_str().ok_or("piProtocol")?;
    let helper = std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .filter(|p| cfg!(target_os = "linux") && p.is_absolute() && p.is_file())
        .or_else(|| std::env::current_exe().ok())
        .ok_or("storage")?;
    let binding: Value = serde_json::from_slice(
        &fs::read(skill_dir.join("client-model.json")).map_err(|_| "piWorkspace")?,
    )
    .map_err(|_| "piWorkspace")?;
    let context = json!({"platform":job.platform,"target":job.target,"root":job.root,"helper":helper,"binding":binding,"piProtocol":api,"candidates":job.candidates});
    let mut command = rpc_command(
        &job.binary,
        dir,
        &skill_dir.join("SKILL.md"),
        key,
        &job.model,
        gateway,
        true,
    );
    if job.platform == "antigravity" {
        // 版本探测或模型请求都可能启动 agy 的自更新，安装期间保持已核验的制品。
        command.env("AGY_CLI_DISABLE_AUTO_UPDATE", "true");
    }
    fs::write(dir.join("setup-context.json"), context.to_string()).map_err(|_| "piWorkspace")?;
    #[cfg(test)]
    {
        let home = job.root.join("home");
        fs::create_dir_all(&home).map_err(|_| "storage")?;
        command
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            .env("CLAUDE_CONFIG_DIR", home.join(".claude"));
    }
    let mut child = command.spawn().map_err(|_| "piStart")?;
    let mut stdin = child.stdin.take().ok_or("piRpc")?;
    let mut reader = BufReader::new(child.stdout.take().ok_or("piRpc")?.take(128 * 1024 * 1024));
    tokio::time::timeout(
        Duration::from_secs(20),
        handshake(&mut stdin, &mut reader, &job.model, api, gateway),
    )
    .await
    .map_err(|_| "piTimeout")??;
    let prompt = format!(
        "{}\n本次任务：{}。工作目录是临时目录，用户目录和 PATH 由工具提供。用 read、write、edit 和 run_command 实施 Skill；用 fetch_artifact 获取远程 Skill 清单声明的制品，connection_files 准备配置草稿，verify_client 在普通环境验收。旧版 Skill 的 inspect、detect 等词表示阶段，通过当前工具实施。使用 setup_progress 报告阶段。{}",
        job.instructions,
        context,
        if job.platform == "gemini" && job.target.kind == "cli" {
            "Gemini CLI 首次直接调用 prepare_gemini 空参数，工具可复用已有安装并自动修复协议。"
        } else if job.platform == "antigravity" {
            "当前 agy 适配器使用 Gemini API Key 模式。connection_files 已准备好 modelProvider=gemini 的草稿，保留它；不要自行修改用户配置或凭据。取得已核实的原生 agy 路径后直接调用 verify_client；它使用本次绑定的模型、真实网关及系统用户环境完成验证。"
        } else {
            ""
        }
    );
    stdin
        .write_all(
            format!(
                "{}\n",
                json!({"type":"prompt","id":"install","message":prompt})
            )
            .as_bytes(),
        )
        .await
        .map_err(|_| "piRpc")?;
    let mut continuations = 0;
    let mut cause = "skillIncomplete";
    let mut credential = None;
    let mut calls = 0;
    let session_start = Instant::now();
    let mut timings = std::collections::HashMap::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(1800);
    loop {
        let event = tokio::select! {
            event = read_event(&mut reader) => event?,
            reason = async { tokio::select! { _ = job.cancellation() => "cancelled", _ = tokio::time::sleep_until(deadline) => "skillTimeout" } } => {
                abort_rpc(&mut stdin,&mut reader).await;
                return Err(reason);
            }
        };
        let name = event["toolName"].as_str().unwrap_or("");
        let detail = &event["result"]["details"];
        match event["type"].as_str() {
            Some("message_end") if event["message"]["stopReason"] == "error" => {
                let (status, category) =
                    error_hints(event["message"]["errorMessage"].as_str().unwrap_or(""));
                job.log.write(
                    "WARN",
                    "skill.inference",
                    format_args!("模型请求失败，状态={status:?}，分类={category}"),
                );
                match (status, category) {
                    (Some(401), _) => return Err("probeAuth"),
                    (Some(402), _) | (_, "额度不足") => return Err("probeQuota"),
                    (Some(429), _) | (_, "请求受限") => cause = "rateLimited",
                    _ => (),
                }
            }
            Some("extension_ui_request")
                if event["method"] == "input" && event["title"] == "activate_credential" =>
            {
                if credential.is_none() {
                    credential = super::credential::ActiveKey::bind(&job.platform, key)?;
                }
                let reply = json!({"type":"extension_ui_response","id":event["id"],"value":"ok"});
                stdin
                    .write_all(format!("{reply}\n").as_bytes())
                    .await
                    .map_err(|_| "piRpc")?;
            }
            Some("extension_ui_request")
                if event["method"] == "input" && event["title"] == "release_credential" =>
            {
                credential.take();
                let reply = json!({"type":"extension_ui_response","id":event["id"],"value":"ok"});
                stdin
                    .write_all(format!("{reply}\n").as_bytes())
                    .await
                    .map_err(|_| "piRpc")?;
            }
            Some("tool_execution_start") => {
                let tool = match name {
                    "run_command" | "prepare_gemini" | "connection_files" | "verify_client"
                    | "setup_progress" | "read" | "write" | "edit" | "fetch_artifact" => name,
                    _ => "other",
                };
                if let Some(id) = event["toolCallId"].as_str() {
                    timings.insert(id.to_owned(), (tool.to_owned(), Instant::now()));
                }
                job.log.write(
                    "INFO",
                    "skill.tool",
                    format_args!(
                        "{} {} 开始 {tool}，会话耗时={}ms",
                        job.platform,
                        job.id,
                        session_start.elapsed().as_millis()
                    ),
                );
                calls += 1;
                if calls > 120 {
                    abort_rpc(&mut stdin, &mut reader).await;
                    return Err("skillBudget");
                }
                if name == "verify_client" {
                    job.progress("verify", None, None, None);
                }
                if name == "fetch_artifact" {
                    job.progress("download", None, None, None);
                }
            }
            Some("tool_execution_update") if name == "fetch_artifact" => {
                let d = &event["partialResult"]["details"];
                job.progress(
                    "download",
                    None,
                    d["downloaded"].as_u64(),
                    d["total"].as_u64(),
                );
            }
            Some("tool_execution_update") if matches!(name, "prepare_gemini" | "verify_client") => {
                let d = &event["partialResult"]["details"];
                if let Some(phase) = d["phase"].as_str() {
                    job.progress(phase, d["preparation"].as_str(), None, None);
                }
                if let Some(
                    protocol @ ("gemini" | "messages" | "responses" | "openai-responses"
                    | "openai-completions"),
                ) = d["protocol"].as_str()
                {
                    let attempt = d["attempt"].as_u64().unwrap_or(1);
                    if let (Some(model), Some(family)) =
                        (d["model"].as_str(), super::job_family(job))
                    {
                        job.log
                            .record_models(&job.platform, family, &job.model, Some(model), key);
                    }
                    let model = d["model"]
                        .as_str()
                        .map(|m| diagnostic_name(m, key))
                        .unwrap_or("未知");
                    let previous = match d["previousCause"].as_str() {
                        Some("geminiKeyGroup") => "原生接口拒绝 Key 分组",
                        Some("clientExit") => "上一接口调用失败",
                        Some("probeModel") => "上一接口不支持模型",
                        Some(_) => "上一接口验证失败",
                        None => "首次尝试",
                    };
                    job.log.write(
                        "INFO",
                        "skill.probe",
                        format_args!(
                            "{} {} 第 {attempt} 次验证，模型={model}，协议={protocol}，原因={previous}，会话耗时={}ms",
                            job.platform, job.id,
                            session_start.elapsed().as_millis()
                        ),
                    );
                    if attempt > 1 {
                        job.retrying_protocol(protocol);
                    }
                }
            }
            Some("tool_execution_end") => {
                if let Some(
                    code @ ("storage"
                    | "profileWrite"
                    | "terminalEntry"
                    | "connectionFilesRequired"
                    | "configConflict"
                    | "clientEntry"
                    | "unknownSource"
                    | "installedModified"
                    | "versionMismatch"
                    | "desktopAdapterMissing"
                    | "geminiKeyGroup"
                    | "probeAuth"
                    | "probeModel"
                    | "probePermission"
                    | "probeResponse"
                    | "processTimeout"
                    | "clientExit"),
                ) = detail["cause"].as_str()
                {
                    job.log.write("WARN", "skill.cause", format_args!("{code}"));
                }
                if let Some((tool, t)) = event["toolCallId"]
                    .as_str()
                    .and_then(|id| timings.remove(id))
                {
                    job.log.write(
                        "INFO",
                        "skill.tool",
                        format_args!(
                            "{} {} {tool} 调用完成，耗时={}ms，错误={}",
                            job.platform,
                            job.id,
                            t.elapsed().as_millis(),
                            event["isError"] == true || detail.get("cause").is_some()
                        ),
                    );
                }
                if event["isError"] == true {
                    continue;
                }
                if name == "setup_failure" {
                    job.fail(detail["cause"].as_str().unwrap_or("skillIncomplete"));
                    return Ok(());
                }
                if name == "setup_progress" {
                    job.progress(
                        detail["phase"].as_str().unwrap_or(""),
                        detail["preparation"].as_str(),
                        None,
                        None,
                    );
                } else if matches!(name, "verify_client" | "prepare_gemini") {
                    if let Some(value) = detail.get("verified") {
                        let entry: super::launch::VerifiedEntry =
                            serde_json::from_value(value.clone()).map_err(|_| "launch")?;
                        entry.validate()?;
                        let family = super::job_family(job).ok_or("noClientModel")?;
                        job.log.record_models(
                            &job.platform,
                            family,
                            &job.model,
                            Some(&entry.model),
                            key,
                        );
                        if let Some(active) = &mut credential {
                            active.commit();
                        }
                        super::installed::Installed {
                            family: family.into(),
                            key_hash: super::installed::key_hash(key),
                            started_at: job.snapshot()["startedAt"].as_u64().unwrap_or_default(),
                            entry,
                            context: json!({"platform": job.platform, "target": job.target, "root":job.root,
                                "helper": helper, "binding": binding}),
                        }.save(&job.root, &job.platform)?;
                        job.ready();
                        return Ok(());
                    }
                    if detail.get("cause").is_none() {
                        continue;
                    }
                    cause = match detail["cause"].as_str() {
                        Some("geminiKeyGroup") => "geminiKeyGroup",
                        Some("geminiRecoveryFailed") => "geminiRecoveryFailed",
                        Some("probeAuth") => return Err("probeAuth"),
                        Some("probePermission") => return Err("probePermission"),
                        Some("configConflict") => "configConflict",
                        Some("probeModel") => "probeModel",
                        _ => "probeResponse",
                    };
                }
            }
            Some("agent_settled") => {
                if continuations >= 2 || event["aborted"] == true {
                    return Err(cause);
                }
                continuations += 1;
                let next = json!({"type":"prompt","message":"实际客户端仍未通过验证。根据工具回执继续执行并调用 verify_client。"});
                stdin
                    .write_all(format!("{next}\n").as_bytes())
                    .await
                    .map_err(|_| "piRpc")?;
            }
            Some("response") if event["success"] == false => return Err("piInference"),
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
    async fn official_pi_uses_gpt_to_select_gemini_using_the_submitted_key() {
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
        let models: Models = serde_json::from_value(json!({"candidates":[
            {"candidate":1,"model":"gemini-first"},{"candidate":2,"model":"gemini-second"}],
            "startup":[], "group":{"family":"gemini","familyName":"Gemini","tools":["gemini cli"]}
        }))
        .unwrap();
        let selection = PiModel {
            pi: "gpt-first",
            pi_api: "openai-completions",
        };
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
            for included in [
                "gemini-cli",
                "gemini-first",
                "gemini-second",
                "优先选择最新旗舰",
                "fallbackProtocols",
                "piProtocol",
            ] {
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
            json!({"model":"gemini-second","protocol":"gemini","baseUrl":"https://token-matrix.com"})
        );
        let config = fs::read_to_string(workspace.path().join("agent/models.json")).unwrap();
        assert!(!config.contains("example-test-only"));
        #[cfg(debug_assertions)]
        {
            let trace = fs::read_to_string(data.path().join("logs/setup.log")).unwrap();
            for expected in [
                "状态码线索=429",
                "错误文本分类=请求受限",
                "[pi.retry]",
                "已观察轮次=2",
                "客户端模型=gemini-second",
            ] {
                assert!(trace.contains(expected), "未记录 {expected}");
            }
            assert!(
                !trace.contains("private-gateway-detail") && !trace.contains("example-test-only")
            );
        }
    }
}
