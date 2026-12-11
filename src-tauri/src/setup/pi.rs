use super::{
    Diagnostics, Result,
    catalog::ResolvedSkill,
    diagnostics::excerpt,
    models::{Models, PiModel, diagnostic_name},
    task::{FAILURE_CODES, Job, known_failure},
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
        format_args!(
            "准备通过 Pi 推理，候选数={}，输入={}",
            candidates.len(),
            excerpt(&context.to_string(), key, 6000)
        ),
    );
    let candidate = infer(command, selection, gateway, &prompt, log, key).await?;
    let model = models.client_name(candidate).inspect_err(|_| {
        log.write(
            "WARN",
            "models.client",
            format_args!("Pi 返回越界编号 {candidate}，候选数={}", candidates.len()),
        );
    })?;
    write_binding(
        workspace.path(),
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
    key: &str,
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
            ask(&mut stdin, &mut reader, prompt, log, key),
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
                &skill_file,
                format!(
                    "{}\n\n## 发布清单\n\n```json\n{}\n```\n",
                    skill.bundle.instructions.trim_end(),
                    skill.bundle.manifest
                ),
            )
        })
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
            "DISPLAY",
            "WAYLAND_DISPLAY",
            "ProgramFiles",
            "ProgramFiles(x86)",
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
        command
            .args([
                "--tools",
                "read,write,edit,run_command,setup_progress,setup_failure",
                "--extension",
            ])
            .arg(
                binary
                    .parent()
                    .unwrap()
                    .with_file_name("setup")
                    .join("extension.ts"),
            );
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

fn read_json(path: &Path) -> Result<Value> {
    let meta = fs::symlink_metadata(path).map_err(|_| "skillIncomplete")?;
    if !meta.is_file() || meta.len() > 1024 * 1024 {
        return Err("skillIncomplete");
    }
    serde_json::from_reader(fs::File::open(path).map_err(|_| "piWorkspace")?)
        .map_err(|_| "skillIncomplete")
}

pub(super) async fn run_skill(job: &Job, key: &str) -> Result<()> {
    let _lock = super::client_lock(&job.root, &job.platform)?;
    let dir = job.workspace.path();
    let binding = read_json(&dir.join("client-model.json"))?;
    let config = read_json(&dir.join("agent/models.json"))?;
    let provider = &config["providers"][PROVIDER];
    let context = json!({"operation":"install", "platform":job.platform,"target":job.target,
        "root":job.root,"binding":binding,"candidates":job.candidates,"piModel":job.model,
        "piProvider":{"baseUrl":provider["baseUrl"],"api":provider["api"],"model":job.model}});
    let mut retried = false;
    let mut attempt_context = context.clone();
    let result = loop {
        super::skill_state::pin(job, &context)?;
        let result = execute_skill(
            &job.binary,
            dir,
            &job.instructions,
            attempt_context.clone(),
            key,
            &job.log,
            Some(job),
            None,
        )
        .await;
        match result {
            Ok(result) => break result,
            Err(cause) => {
                // RPC 取消、推理失败也必须回放 Skill 已封存的本轮恢复步骤。
                let pending = job
                    .root
                    .join(format!("connection-{}.pending", job.platform));
                let has_pending = pending.try_exists().map_err(|_| "recordStorage")?;
                job.log.write(
                    "WARN",
                    "skill.recovery",
                    format_args!(
                        "任务={}，安装返回={cause}，存在待恢复记录={has_pending}",
                        job.id
                    ),
                );
                if has_pending {
                    let recovery =
                        super::skill_state::replay(&job.root, &job.platform, "recover").await;
                    job.log.write(
                        if recovery.is_err() { "WARN" } else { "INFO" },
                        "skill.recovery",
                        format_args!(
                            "任务={}，自动恢复结果={}",
                            job.id,
                            recovery.as_ref().err().copied().unwrap_or("完成")
                        ),
                    );
                    recovery?;
                }
                if cause == "recoveryScriptChanged" && !retried && !has_pending {
                    if job.is_cancelled() {
                        return Err("cancelled");
                    }
                    retried = true;
                    attempt_context["retryReason"] = json!(
                        "恢复脚本在封存后发生变化。本轮先在临时路径编辑、检查语法，并在隔离目录验证 recover 可执行，再一次性发布到固定路径，继续按本次 Skill 执行。"
                    );
                    job.log.write(
                        "INFO",
                        "skill.retry",
                        format_args!(
                            "任务={}，恢复脚本已变化，无待恢复事务，自动重新准备 1/1",
                            job.id
                        ),
                    );
                    continue;
                }
                return Err(cause);
            }
        }
    };
    let entry: super::launch::VerifiedEntry =
        serde_json::from_value(result["entry"].clone()).map_err(|_| "launch")?;
    let family = super::job_family(job).ok_or("noClientModel")?;
    if !job.candidates.iter().any(|c| c["model"] == entry.model) {
        return Err("noClientModel");
    }
    entry.validate()?;
    super::skill_state::seal(job)?;
    super::installed::Installed {
        family: family.into(),
        key_hash: super::installed::key_hash(key),
        started_at: job.snapshot()["startedAt"].as_u64().unwrap_or_default(),
        entry,
        context,
    }
    .save(&job.root, &job.platform)?;
    job.log.record_models(
        &job.platform,
        family,
        &job.model,
        result["entry"]["model"].as_str(),
        key,
    );
    job.ready();
    Ok(())
}

pub(super) async fn manage(
    binary: &Path,
    root: &Path,
    platform: &str,
    operation: &str,
    key: &str,
    log: &Diagnostics,
) -> Result<()> {
    let (instructions, mut context) = super::skill_state::load(root, platform)?;
    let workspace = tempfile::Builder::new()
        .prefix("agent-init-manage-")
        .tempdir()
        .map_err(|_| "piWorkspace")?;
    let dir = workspace.path();
    context["operation"] = json!(operation);
    context["directory"] = json!(root);
    context["entry"] = json!(super::installed::Installed::load(root, platform)?.map(|r| r.entry));
    let provider = &context["piProvider"];
    let model = context["piModel"].as_str().ok_or("piModel")?;
    let gateway = provider["baseUrl"].as_str().ok_or("piGateway")?;
    if !trusted_gateway(gateway) {
        return Err("piGateway");
    }
    let config = json!({"providers":{(PROVIDER):{"baseUrl":gateway,"api":provider["api"],"apiKey":format!("${KEY_ENV}"),"models":[{"id":model,"name":model}]}}});
    fs::create_dir(dir.join("agent"))
        .and_then(|_| fs::write(dir.join("agent/models.json"), config.to_string()))
        .map_err(|_| "piWorkspace")?;
    execute_skill(binary, dir, &instructions, context, key, log, None, None)
        .await
        .map(|_| ())
}

pub(super) async fn execute_skill(
    binary: &Path,
    dir: &Path,
    instructions: &str,
    mut context: Value,
    key: &str,
    log: &Diagnostics,
    job: Option<&Job>,
    progress: Option<&super::suite::Progress>,
) -> Result<Value> {
    let skill_file = dir.join("active-skill").join("SKILL.md");
    fs::create_dir_all(skill_file.parent().ok_or("piWorkspace")?)
        .and_then(|_| fs::write(&skill_file, instructions))
        .map_err(|_| "piWorkspace")?;
    let attempt = tempfile::Builder::new()
        .prefix("verify-")
        .tempdir_in(dir)
        .map_err(|_| "piWorkspace")?;
    let challenge = format!(
        "OK-{}",
        attempt
            .path()
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("piWorkspace")?
    );
    context["failureCodes"] = json!(FAILURE_CODES);
    context["challenge"] = json!(challenge);
    let result_path = dir.join("skill-result.json");
    match fs::remove_file(&result_path) {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(_) => return Err("piWorkspace"),
    }
    fs::write(dir.join("setup-context.json"), context.to_string()).map_err(|_| "piWorkspace")?;
    let task_id = job
        .map(|j| j.id.as_str())
        .or_else(|| progress.map(|p| p.id.as_str()))
        .unwrap_or("manage");
    let prompt = "同一轮读取 active-skill/SKILL.md 和 setup-context.json。按 operation 执行 Skill。同一阶段互不依赖的只读检查可以合并，写入操作遵循 Skill 的事务顺序。每次 run_command 填写 purpose。完成后将结果写入 skill-result.json。";
    log.write(
        "INFO",
        "skill.input",
        format_args!(
            "任务={task_id}，Skill 字节={}，Skill SHA-256={}，提示词={}，任务参数={}",
            instructions.len(),
            {
                use sha2::{Digest, Sha256};
                format!("{:x}", Sha256::digest(instructions.as_bytes()))
            },
            excerpt(prompt, key, 1000),
            excerpt(&context.to_string(), key, 6000)
        ),
    );
    let model = context["piModel"].as_str().ok_or("piModel")?;
    let api = context["piProvider"]["api"].as_str().ok_or("piProtocol")?;
    let gateway = context["piProvider"]["baseUrl"]
        .as_str()
        .ok_or("piGateway")?;
    let mut command = rpc_command(binary, dir, &skill_file, key, model, gateway, true);
    #[cfg(test)]
    if let Some(job) = job {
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
        handshake(&mut stdin, &mut reader, model, api, gateway),
    )
    .await
    .map_err(|_| "piTimeout")??;
    stdin
        .write_all(format!("{}\n", json!({"type":"prompt","message":prompt})).as_bytes())
        .await
        .map_err(|_| "piRpc")?;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(1800);
    let cancelled = async {
        if let Some(j) = job {
            j.cancellation().await;
        } else {
            std::future::pending::<()>().await;
        }
    };
    tokio::pin!(cancelled);
    let mut proofs = Vec::new();
    let mut calls = 0;
    let mut inference_failure = None;
    let mut turn_started = Instant::now();
    let mut active_calls = std::collections::HashMap::new();
    let mut script_writes = std::collections::HashMap::new();
    let mut published_script = None;
    let mut turns = 0;
    loop {
        let event = tokio::select! {
            event = read_event(&mut reader) => event?,
            _ = &mut cancelled => { abort_rpc(&mut stdin, &mut reader).await; return Err("cancelled"); }
            _ = tokio::time::sleep_until(deadline) => { abort_rpc(&mut stdin, &mut reader).await; return Err("skillTimeout"); }
        };
        let name = event["toolName"].as_str().unwrap_or("");
        let tool = match name {
            "read" | "write" | "edit" | "run_command" | "setup_progress" | "setup_failure" => name,
            _ => "unknown",
        };
        let call_id = event["toolCallId"].as_str().unwrap_or("");
        let detail = &event["result"]["details"];
        match event["type"].as_str() {
            Some("turn_start") => {
                turn_started = Instant::now();
                turns += 1;
                if let Some(p) = progress {
                    p.event("Pi 正在根据上一步结果选择操作".into());
                }
            }
            Some("auto_retry_start") => {
                log.write(
                    "WARN",
                    "skill.inference",
                    format_args!(
                        "任务={task_id}，模型请求计划重试 {}/{}，等待={}ms，错误={}",
                        event["attempt"].as_u64().unwrap_or(1),
                        event["maxAttempts"].as_u64().unwrap_or(0),
                        event["delayMs"].as_u64().unwrap_or(0),
                        excerpt(event["errorMessage"].as_str().unwrap_or(""), key, 800)
                    ),
                );
                if let Some(p) = progress {
                    p.event(format!(
                        "模型请求重试，第 {} 次，等待 {} ms",
                        event["attempt"].as_u64().unwrap_or(1),
                        event["delayMs"].as_u64().unwrap_or(0)
                    ));
                }
            }
            Some("tool_execution_start") => {
                if let Some(p) = progress {
                    p.tool_started(tool);
                }
                calls += 1;
                if calls > 240 {
                    abort_rpc(&mut stdin, &mut reader).await;
                    return Err("skillBudget");
                }
                let context = if tool == "run_command" {
                    let args = &event["args"];
                    let purpose = match args["purpose"].as_str() {
                        Some(
                            value @ ("discover" | "checkVersion" | "checkDigest" | "backup"
                            | "download" | "install" | "configure" | "probe" | "recover"
                            | "restore" | "remove" | "launch"),
                        ) => value,
                        _ => "未标注",
                    };
                    let mode = if args["program"].is_string() {
                        "直接执行"
                    } else {
                        "shell"
                    };
                    format!("，用途={purpose}，方式={mode}")
                } else {
                    String::new()
                };
                let label = match (tool, event["args"]["purpose"].as_str()) {
                    ("run_command", Some("discover")) => "检查本机安装入口",
                    ("run_command", Some("checkDigest")) => "校验安装包摘要",
                    ("run_command", Some("checkVersion")) => "读取实际版本",
                    ("run_command", Some("download")) => "下载官方制品",
                    ("run_command", Some("install")) => "执行安装",
                    ("run_command", Some("probe")) => "验证客户端连接",
                    ("run_command", _) => "执行本机命令",
                    ("read", _) => "读取安装说明和任务参数",
                    ("write" | "edit", _) => "写入安装文件",
                    ("setup_progress", _) => "更新安装阶段",
                    _ => "处理工具结果",
                };
                if let Some(j) = job {
                    j.activity(label, false, false);
                }
                if let Some(p) = progress {
                    p.event(format!("调用 #{calls} · {label}"));
                }
                if tool == "write"
                    && let Some(content) =
                        job.and_then(|j| super::skill_state::script_write(j, &event["args"]))
                {
                    script_writes.insert(call_id.to_owned(), content);
                }
                active_calls.insert(call_id.to_owned(), (calls, Instant::now(), label));
                // write 的正文可能是整份脚本，其余工具的参数通常很短。
                let limit = if tool == "write" { 3000 } else { 2000 };
                log.write(
                    "INFO",
                    "skill.tool",
                    format_args!(
                        "任务={task_id}，调用#{calls}，开始 {tool}{context}，参数={}",
                        excerpt(&event["args"].to_string(), key, limit)
                    ),
                );
            }
            Some("tool_execution_end") => {
                let timing = active_calls.remove(call_id);
                let failed = event["isError"] == true;
                let exit = detail["exitCode"].as_i64();
                let hint = match detail["failure"].as_str() {
                    Some("permission") => "，错误线索=权限不足",
                    Some("shellSyntax") => "，错误线索=shell 语法错误",
                    Some("diskFull") => "，错误线索=磁盘已满",
                    Some("notFound") => "，错误线索=文件或命令缺失",
                    Some("network") => "，错误线索=网络异常",
                    Some("unknown") => "，错误线索=未识别",
                    _ => "",
                };
                let level = if failed || !hint.is_empty() || exit.is_some_and(|code| code != 0) {
                    "WARN"
                } else {
                    "INFO"
                };
                let call_index = timing.as_ref().map(|(index, _, _)| *index);
                let call = timing
                    .map(|(index, started, label)| {
                        if let Some(j) = job {
                            j.activity(label, true, level == "WARN");
                        }
                        if let Some(p) = progress {
                            p.event(format!(
                                "调用 #{index} · {label} · {}（{} ms{}）",
                                if level == "WARN" {
                                    "未完成"
                                } else {
                                    "完成"
                                },
                                started.elapsed().as_millis(),
                                exit.map_or(String::new(), |n| format!("，退出码 {n}"))
                            ));
                        }
                        format!("调用#{index}，耗时={}ms", started.elapsed().as_millis())
                    })
                    .unwrap_or_else(|| "缺少开始事件".into());
                let exit_info = exit
                    .map(|code| format!("，退出码={code}"))
                    .unwrap_or_default();
                log.write(
                    level,
                    "skill.tool",
                    format_args!(
                        "任务={task_id}，{call}，结束 {tool}，工具报错={failed}{exit_info}{hint}"
                    ),
                );
                log_tool_output(log, task_id, call_index, tool, &event, level == "WARN", key);
                if let (Some(spawn), Some(exit)) = (
                    detail["probeTiming"]["spawnMs"].as_u64(),
                    detail["probeTiming"]["exitMs"].as_u64(),
                ) {
                    let first = detail["probeTiming"]["firstStdoutMs"]
                        .as_u64()
                        .map(|ms| format!("{ms}ms"))
                        .unwrap_or_else(|| "无输出".into());
                    log.write("INFO", "skill.probe", format_args!(
                        "任务={task_id}，从发起探针起算，进程启动={spawn}ms，首次标准输出={first}，进程退出={exit}ms"
                    ));
                }
                if name == "setup_failure" {
                    // Pi 可能在调用扩展之前拒绝枚举外的参数，忽略验证错误正文。
                    let cause = if failed {
                        None
                    } else {
                        detail["cause"].as_str()
                    };
                    let code = known_failure(cause).unwrap_or("skillIncomplete");
                    if let Some(job) = job {
                        job.fail(code);
                    }
                    return Err(code);
                }
                let written = script_writes.remove(call_id);
                if failed {
                    continue;
                }

                if let Some(written) = written {
                    if published_script
                        .as_ref()
                        .is_some_and(|previous| previous != &written)
                    {
                        return Err("recoveryScriptChanged");
                    }
                    published_script = Some(written);
                }
                if let Some(job) = job {
                    if matches!(name, "write" | "edit" | "run_command") {
                        super::skill_state::checkpoint_if_present(job)?;
                    }
                }
                match name {
                    "run_command" => {
                        if let Some(program) = detail["probeProgram"].as_str() {
                            proofs.push((
                                PathBuf::from(program),
                                detail["firstArg"].as_str().map(PathBuf::from),
                            ));
                        }
                    }
                    "setup_progress" => {
                        if let Some(p) = progress {
                            let stage = match detail["phase"].as_str() {
                                Some("detect") => "检查设备",
                                Some("download") => "准备下载安装包",
                                Some("install") => "安装程序",
                                Some("verify") => "核验安装入口",
                                _ => "处理中",
                            };
                            p.event(format!("Pi 报告 · {stage}"));
                        }
                        if let Some(j) = job {
                            j.progress(
                                detail["phase"].as_str().unwrap_or(""),
                                detail["preparation"].as_str(),
                                None,
                                None,
                            );
                        }
                    }
                    _ => (),
                }
            }
            Some("message_end") if event["message"]["stopReason"] == "error" => {
                let (status, category) =
                    error_hints(event["message"]["errorMessage"].as_str().unwrap_or(""));
                let http = status
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "未提供".into());
                let detail = format!(
                    "模型请求失败 · {category} · HTTP {http} · 耗时 {} 秒",
                    turn_started.elapsed().as_secs()
                );
                log.write(
                    "WARN",
                    "skill.inference",
                    format_args!(
                        "任务={task_id}，{detail}，错误={}",
                        excerpt(
                            event["message"]["errorMessage"].as_str().unwrap_or(""),
                            key,
                            800
                        )
                    ),
                );
                if let Some(p) = progress {
                    p.event(detail);
                }
                // message_end 结束的是一次模型请求，Pi 随后可能在同一会话内退避重试。
                inference_failure = Some(match (status, category) {
                    (Some(402), _) | (_, "额度不足") => "probeQuota",
                    (Some(401), _) | (_, "密钥无效") => "invalidKey",
                    (Some(403), _) => "probePermission",
                    (Some(429), _) | (_, "请求受限") => "rateLimited",
                    (Some(408 | 504), _) | (_, "请求超时") => "piInferenceTimeout",
                    (_, "连接中断") => "network",
                    (Some(500..=599), _) | (_, "模型通道不可用") => "piUpstream",
                    _ => "piInference",
                });
            }
            Some("message_end") if event["message"]["role"] == "assistant" => {
                inference_failure = None;
                log_reply(log, task_id, turns, &event["message"], key);
            }
            Some("agent_settled") => {
                if event["aborted"] == true {
                    log.write(
                        "WARN",
                        "skill.result",
                        format_args!("任务={task_id}，Pi 会话已中止"),
                    );
                    return Err("cancelled");
                }
                if let Some(code) = inference_failure {
                    log.write(
                        "WARN",
                        "skill.result",
                        format_args!("任务={task_id}，会话以模型请求失败结束，错误码={code}"),
                    );
                    return Err(code);
                }
                let result = read_json(&result_path).inspect_err(|code| {
                    log.write(
                        "WARN",
                        "skill.result",
                        format_args!(
                            "任务={task_id}，会话结束但没有可用的 skill-result.json，错误码={code}，模型轮次={turns}，工具调用={calls}"
                        ),
                    )
                })?;
                let matches = result["challenge"] == challenge;
                log.write(
                    if matches { "INFO" } else { "WARN" },
                    "skill.result",
                    format_args!(
                        "任务={task_id}，回执挑战{}，回执={}",
                        if matches { "一致" } else { "不一致" },
                        excerpt(&result.to_string(), key, 3000)
                    ),
                );
                if !matches {
                    return Err("skillIncomplete");
                }
                if job.is_some() {
                    validate_proof(&result["entry"], &proofs).inspect_err(|code| {
                        log.write(
                            "WARN",
                            "skill.result",
                            format_args!(
                                "任务={task_id}，回执入口未通过探针核对，错误码={code}，已记录探针={}",
                                proofs.len()
                            ),
                        )
                    })?;
                }
                return Ok(result);
            }
            Some("auto_retry_end") if event["success"] == false => {
                log.write(
                    "WARN",
                    "skill.inference",
                    format_args!(
                        "任务={task_id}，模型请求重试已用尽，最后错误={}",
                        excerpt(event["finalError"].as_str().unwrap_or(""), key, 800)
                    ),
                );
            }
            Some("response") if event["success"] == false => {
                log.write(
                    "WARN",
                    "skill.inference",
                    format_args!(
                        "任务={task_id}，Pi 拒绝 {} 命令，错误={}",
                        excerpt(event["command"].as_str().unwrap_or(""), key, 64),
                        excerpt(event["error"].as_str().unwrap_or(""), key, 800)
                    ),
                );
                return Err("piInference");
            }
            _ => (),
        }
    }
}

// 模型每轮输出：文本、思考摘要、工具调用（参数在工具开始时记录）和用量。
fn log_reply(log: &Diagnostics, task_id: &str, turn: u32, message: &Value, key: &str) {
    let blocks = message["content"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let joined = |kind: &str, field: &str| {
        blocks
            .iter()
            .filter(|b| b["type"] == kind)
            .filter_map(|b| b[field].as_str())
            .collect::<Vec<_>>()
            .join("\n")
    };
    let calls = blocks
        .iter()
        .filter(|b| b["type"] == "toolCall")
        .map(|b| {
            let mut call = b["name"].as_str().unwrap_or("?").to_owned();
            if let Some(error) = b["argumentsError"].as_str() {
                call.push_str(&format!("（参数无效：{}）", excerpt(error, key, 600)));
            }
            call
        })
        .collect::<Vec<_>>()
        .join("、");
    let usage = &message["usage"];
    let error = message["errorMessage"]
        .as_str()
        .filter(|text| !text.is_empty())
        .map(|text| format!("，错误={}", excerpt(text, key, 800)))
        .unwrap_or_default();
    log.write(
        if message["stopReason"] == "error" { "WARN" } else { "INFO" },
        "skill.llm",
        format_args!(
            "任务={task_id}，第 {turn} 轮回复，结束原因={}，耗时={}ms，令牌 输入={} 输出={} 缓存读={}，响应模型={}，文本={}，思考={}，工具调用=[{calls}]{error}",
            message["stopReason"].as_str().unwrap_or("未知"),
            message["durationMs"].as_u64().map_or("未知".into(), |n| n.to_string()),
            usage["input"].as_u64().unwrap_or(0),
            usage["output"].as_u64().unwrap_or(0),
            usage["cacheRead"].as_u64().unwrap_or(0),
            excerpt(
                message["responseModel"]
                    .as_str()
                    .or(message["model"].as_str())
                    .unwrap_or(""),
                key,
                120
            ),
            excerpt(&joined("text", "text"), key, 2000),
            excerpt(&joined("thinking", "thinking"), key, 1500),
        ),
    );
}

// 工具返回给模型的内容。run_command 拆出标准输出和标准错误，失败时保留更多末尾内容。
fn log_tool_output(
    log: &Diagnostics,
    task_id: &str,
    call_index: Option<usize>,
    tool: &str,
    event: &Value,
    failed: bool,
    key: &str,
) {
    let text: String = event["result"]["content"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .filter_map(|part| part["text"].as_str())
        .collect();
    let output = serde_json::from_str::<Value>(&text)
        .ok()
        .filter(|_| tool == "run_command" && event["isError"] != true);
    let message = match output {
        Some(out) => {
            let limit = if failed { 4000 } else { 2000 };
            format!(
                "标准输出={}，标准错误={}",
                excerpt(out["stdout"].as_str().unwrap_or(""), key, limit),
                excerpt(out["stderr"].as_str().unwrap_or(""), key, limit)
            )
        }
        // read 返回的通常是已知的 Skill 和任务参数，只保留开头供核对。
        None if tool == "read" && !failed => format!("结果={}", excerpt(&text, key, 400)),
        None => format!("结果={}", excerpt(&text, key, 1500)),
    };
    let call = call_index
        .map(|index| format!("调用#{index}"))
        .unwrap_or_else(|| "缺少开始事件".into());
    log.write(
        if failed { "WARN" } else { "INFO" },
        "skill.output",
        format_args!("任务={task_id}，{call}，{tool} 返回，{message}"),
    );
}

fn validate_proof(entry: &Value, proofs: &[(PathBuf, Option<PathBuf>)]) -> Result<()> {
    let program = entry["probe"]
        .as_str()
        .or_else(|| entry["program"].as_str())
        .ok_or("probeResponse")?;
    let script = entry["script"].as_str().map(Path::new);
    let path = Path::new(program)
        .canonicalize()
        .map_err(|_| "probeResponse")?;
    if let Some(expected) = entry["probeHash"].as_str() {
        use sha2::{Digest, Sha256};
        let mut digest = Sha256::new();
        std::io::copy(
            &mut fs::File::open(&path).map_err(|_| "probeResponse")?,
            &mut digest,
        )
        .map_err(|_| "probeResponse")?;
        if format!("{:x}", digest.finalize()) != expected {
            return Err("probeResponse");
        }
    }
    if proofs.iter().any(|(p, arg)| {
        p.canonicalize().ok().as_ref() == Some(&path)
            && script.is_none_or(|s| arg.as_deref() == Some(s))
    }) {
        Ok(())
    } else {
        Err("probeResponse")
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
    } else if text.contains("timed out") || text.contains("timeout") || text.contains("etimedout") {
        "请求超时"
    } else if [
        "econnreset",
        "connection reset",
        "connection error",
        "socket hang up",
        "fetch failed",
        "connection terminated",
    ]
    .iter()
    .any(|marker| text.contains(marker))
    {
        "连接中断"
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
    key: &str,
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
                        format_args!(
                            "同一启动模型计划重试 {retry}/{max}，等待={delay}ms，错误={}",
                            excerpt(event["errorMessage"].as_str().unwrap_or(""), key, 800)
                        ),
                    );
                }
            }
            Some("auto_retry_end") if event["success"] == false => {
                log.write(
                    "WARN",
                    "pi.retry",
                    format_args!(
                        "同一启动模型重试已用尽，最后错误={}",
                        excerpt(event["finalError"].as_str().unwrap_or(""), key, 800)
                    ),
                );
            }
            Some("message_end") if event["message"]["role"] == "assistant" => {
                let reply = &event["message"];
                log_reply(log, "选模", attempts, reply, key);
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
        assert_eq!(
            fs::read_dir(workspace.path().join("setup-gemini"))
                .unwrap()
                .count(),
            1
        );
        let markdown = fs::read_to_string(workspace.path().join("setup-gemini/SKILL.md")).unwrap();
        assert!(markdown.contains("## 发布清单"));
        let binding: Value =
            serde_json::from_slice(&fs::read(workspace.path().join("client-model.json")).unwrap())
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
                trace.contains("private-gateway-detail") && !trace.contains("example-test-only")
            );
        }
    }
}
