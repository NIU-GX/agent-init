use super::{
    Diagnostics,
    catalog::{Bundle, ResolvedSkill, Target},
    install::Installation,
    models::PiModel,
    pi,
    task::Job,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, sync::Arc, time::Duration};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

#[cfg(all(dev, debug_assertions))]
#[tokio::test]
#[ignore = "需要网络；显式设置 AGENT_INIT_TEST_PUBLIC_GEMINI=1 后下载到临时目录"]
async fn published_gemini_installs_and_verifies_in_a_fresh_directory() {
    if std::env::var("AGENT_INIT_TEST_PUBLIC_GEMINI").as_deref() != Ok("1") {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let log = Diagnostics::new(root.path());
    let sources = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("skills");
    let skill = super::catalog::local::target(&sources, "gemini", "gemini-cli", "cli").unwrap();
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let mut target = skill.target.clone();
    target.connection.base_url = format!("http://{}", listener.local_addr().unwrap());
    let install = Installation::new(
        target,
        "gemini",
        "gpt-fixture".into(),
        root.path(),
        root.path().join("profile"),
    )
    .unwrap();
    if let Some(dir) = std::env::var_os("AGENT_INIT_TEST_ARTIFACTS") {
        let cache = root.path().join("artifacts");
        fs::create_dir_all(&cache).unwrap();
        for item in install
            .target
            .artifact
            .iter()
            .chain(install.target.runtimes.iter().map(|r| &r.artifact))
        {
            let source = std::path::Path::new(&dir).join(&item.sha256);
            if source.is_file() {
                fs::copy(source, cache.join(&item.sha256)).unwrap();
            }
        }
    }
    install.download(&log, &|_, _| {}).await.unwrap();
    install.install(&log).await.unwrap();
    assert!(install.detected().await.unwrap());
    install.configure().unwrap();
    let native_ok = gemini_gateway(&listener, "gemini", false);
    tokio::time::timeout(Duration::from_secs(45), async {
        tokio::join!(
            async { install.verify("fixture-local-only", &log).await.unwrap() },
            native_ok
        )
    })
    .await
    .unwrap();
    assert!(!install.profile.join(".gemini/trustedFolders.json").exists());
    assert_eq!(
        install.bind("gpt-fixture", "other"),
        Err("unsupportedProtocol")
    );

    assert_eq!(install.protocols(), ["gemini"]);
    assert_eq!(
        install.bind("gpt-fixture", "openai-responses"),
        Err("unsupportedProtocol")
    );
    install.configure().unwrap();
    tokio::time::timeout(Duration::from_secs(45), async {
        tokio::join!(
            async {
                assert_eq!(
                    install.verify("fixture-local-only", &log).await,
                    Err("geminiKeyGroup")
                );
            },
            gemini_gateway(&listener, "gemini", true)
        );
    })
    .await
    .unwrap();
    install.remove_native_binding().await.unwrap();
    let settings: Value =
        serde_json::from_slice(&fs::read(install.profile.join(".gemini/settings.json")).unwrap())
            .unwrap();
    assert!(settings.pointer("/security/auth/selectedType").is_none());
    assert!(
        !fs::read_to_string(install.profile.join(".gemini/.env"))
            .unwrap()
            .contains("GOOGLE_GEMINI_BASE_URL")
    );
}

#[cfg(all(dev, debug_assertions))]
async fn gemini_gateway(listener: &tokio::net::TcpListener, protocol: &str, reject: bool) {
    let (socket, _) = listener.accept().await.unwrap();
    let mut input = BufReader::new(socket);
    let mut line = String::new();
    input.read_line(&mut line).await.unwrap();
    let (path, auth) = match protocol {
        "gemini" => (
            "/v1beta/models/gpt-fixture:streamGenerateContent",
            "x-goog-api-key: fixture-local-only",
        ),
        "openai-completions" => (
            "/v1/chat/completions",
            "authorization: Bearer fixture-local-only",
        ),
        "openai-responses" => ("/v1/responses", "authorization: Bearer fixture-local-only"),
        _ => unreachable!(),
    };
    assert!(line.starts_with(&format!("POST {path}")));
    let mut length = None;
    let mut authorized = false;
    loop {
        line.clear();
        assert!(input.read_line(&mut line).await.unwrap() > 0);
        if line == "\r\n" {
            break;
        }
        authorized |= line.trim().eq_ignore_ascii_case(auth);
        if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = Some(n.trim().parse::<usize>().unwrap());
        }
    }
    assert!(authorized);
    let mut bytes = vec![0; length.unwrap()];
    input.read_exact(&mut bytes).await.unwrap();
    let request: Value = serde_json::from_slice(&bytes).unwrap();
    assert!(request.to_string().contains("Reply with only the word OK"));
    if protocol != "gemini" {
        assert_eq!(request["model"], "gpt-fixture");
    }
    let (status, content_type, body) = if reject {
        ("400 Bad Request","application/json",json!({"error":{"code":400,"status":"INVALID_ARGUMENT","message":"API key group platform is not gemini"}}).to_string())
    } else {
        let event = match protocol {
            "gemini" => {
                json!({"candidates":[{"content":{"role":"model","parts":[{"text":"OK"}]},"finishReason":"STOP","index":0}]})
            }
            "openai-responses" => {
                json!({"type":"response.completed","response":{"output":[{"type":"message","content":[{"type":"output_text","text":"OK"}]}]}})
            }
            _ => json!({"choices":[{"delta":{"content":"OK"},"finish_reason":"stop"}]}),
        };
        ("200 OK", "text/event-stream", format!("data: {event}\n\n"))
    };
    input.get_mut().write_all(format!("HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes()).await.unwrap();
}

// 运行真实 Pi 和真实的子进程探针。制品、密钥与网关均为测试替身。
#[tokio::test]
#[ignore = "需要已准备的官方 Pi 可执行程序和 Rust 编译器"]
async fn official_pi_executes_skill_tool_until_verified() {
    let root = tempfile::tempdir().unwrap();
    let exe = std::env::current_exe().unwrap();
    let binary = pi::binary_path(exe.parent().unwrap().parent().unwrap());
    let stub = root.path().join("fixture.rs");
    let product = root
        .path()
        .join(format!("fixture{}", std::env::consts::EXE_SUFFIX));
    fs::write(&stub,r##"
        fn main(){
            let args:Vec<_>=std::env::args().collect();
            if args.iter().any(|s|s=="--version"){println!("2.1.1");return;}
            assert!(std::env::var_os("TOKEN_MATRIX_API_KEY").is_none());
            assert!(std::env::var_os("ANTHROPIC_AUTH_TOKEN").is_none());
            assert!(!args.iter().any(|s|s=="--model"));
            let config=std::path::PathBuf::from(std::env::var_os("HOME").unwrap()).join(".claude/settings.json");
            let contents=std::fs::read_to_string(&config).unwrap();
            if contents.contains("old-model"){
                let edited = contents.replace(r#""KEEP": "custom""#, r#""KEEP": "custom", "PLUGIN_SETTING": "added""#);
                assert_ne!(edited, contents);
                std::fs::write(&config, edited).unwrap();
                eprintln!("fixture diagnostic stack");
                eprintln!("{}",r#"{"error":{"code":400,"message":"model_not_found example-test-only"}}"#);
                std::process::exit(1);
            }
            assert!(contents.contains("gpt-target") && contents.contains("ANTHROPIC_AUTH_TOKEN"));
            assert!(contents.contains("https://token-matrix.com") && contents.contains("example-test-only"));
            let token = args.iter().find_map(|s|s.strip_prefix("Reply with only ")).unwrap();
            println!("{{\"type\":\"result\",\"subtype\":\"success\",\"result\":\"{token}\"}}");
        }"##).unwrap();
    assert!(
        tokio::process::Command::new("rustc")
            .arg(&stub)
            .arg("-o")
            .arg(&product)
            .status()
            .await
            .unwrap()
            .success()
    );
    let sha = format!("{:x}", Sha256::digest(fs::read(&product).unwrap()));
    let cache = root.path().join("artifacts");
    fs::create_dir(&cache).unwrap();
    fs::copy(product, cache.join(&sha)).unwrap();
    let target:Target=serde_json::from_value(json!({"os":"windows","arch":"x64","kind":"cli",
        "adapter":"claude-cli-messages","product":"claude-code","version":"2.1.1",
        "connection":{"baseUrl":"https://token-matrix.com","protocol":"messages"},
        "artifact":{"urls":["https://example.invalid/client"],"redirectOrigins":[],"sha256":sha,"install":{"operation":"copyExecutable"}}
    })).unwrap();
    let instructions = super::catalog::local::target(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../skills"),
        "claude",
        "claude-code",
        "cli",
    )
    .unwrap()
    .bundle
    .instructions;
    let skill = ResolvedSkill {
        target: target.clone(),
        bundle: Bundle {
            manifest: json!({"name":"setup-claude","platform":"claude"}),
            instructions: instructions.clone(),
        },
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let gateway = format!("http://{}/v1", listener.local_addr().unwrap());
    let selection = PiModel {
        pi: "gpt-pi",
        pi_api: "openai-completions",
    };
    let (ws, _) = pi::prepare(&binary, &skill, &selection, "example-test-only", &gateway).unwrap();
    let home = root.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let product = home.join(format!("claude{}", std::env::consts::EXE_SUFFIX));
    let settings = home.join(".claude/settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    let original = json!({"apiKeyHelper":"old-helper","env":{"KEEP":"custom","ANTHROPIC_API_KEY":"previous-test-key"}});
    fs::write(&settings, original.to_string()).unwrap();
    assert!(!product.exists());
    fs::write(
        ws.path().join("client-model.json"),
        json!({"model":"old-model","protocol":"messages","baseUrl":"https://token-matrix.com"})
            .to_string(),
    )
    .unwrap();
    let job = Job::new(
        "claude".into(),
        target,
        root.path().into(),
        ws,
        "gpt-pi".into(),
        binary,
        instructions.into(),
        vec![json!({"candidate":1,"model":"gpt-target","family":"gpt"})],
        Arc::new(Diagnostics::new(root.path())),
    );
    let server = serve_pi_steps(&listener, &product, job.workspace.path());
    tokio::time::timeout(Duration::from_secs(60), async {
        let (result, ()) = tokio::join!(pi::run_skill(&job, "example-test-only"), server);
        result.unwrap();
    })
    .await
    .unwrap();
    assert_eq!(job.status(), "ready");
    assert!(home.join(".claude/settings.json").is_file());
    let runtime = job.binary.clone();
    drop(job);
    let record = super::installed::Installed::load(root.path(), "claude")
        .unwrap()
        .unwrap();
    assert_eq!(record.snapshot("claude")["status"], "ready");
    assert_eq!(record.family, "gpt");
    record.entry.validate().unwrap();
    assert!(
        !fs::read_to_string(root.path().join("installed-claude.json"))
            .unwrap()
            .contains("example-test-only")
    );
    super::installed::forget(root.path(), "claude").unwrap();
    assert!(
        super::installed::Installed::load(root.path(), "claude")
            .unwrap()
            .is_none()
    );
    let settings = home.join(".claude/settings.json");
    let mut doc: Value = serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap();
    doc["theme"] = json!("dark");
    doc["env"]["AFTER_INSTALL"] = json!("keep");
    fs::write(&settings, doc.to_string()).unwrap();
    for action in ["remove", "restore"] {
        let status = tokio::process::Command::new(&runtime)
            .env("BUN_BE_BUN", "1")
            .env("CLAUDE_CONFIG_DIR", home.join(".claude"))
            .arg(
                runtime
                    .parent()
                    .unwrap()
                    .with_file_name("setup")
                    .join("remove-key.mjs"),
            )
            .arg(root.path())
            .args(["claude", action])
            .status()
            .await
            .unwrap();
        assert!(status.success());
        if action == "remove" {
            let removed: Value = serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap();
            assert!(removed["env"].get("ANTHROPIC_AUTH_TOKEN").is_none());
            assert_eq!(removed["env"]["AFTER_INSTALL"], "keep");
        }
    }
    let restored: Value = serde_json::from_slice(&fs::read(settings).unwrap()).unwrap();
    let mut expected = original;
    expected["theme"] = json!("dark");
    expected["env"]["AFTER_INSTALL"] = json!("keep");
    expected["env"]["PLUGIN_SETTING"] = json!("added");
    assert_eq!(restored, expected);
}

async fn serve_pi_steps(
    listener: &tokio::net::TcpListener,
    product: &std::path::Path,
    workspace: &std::path::Path,
) {
    let steps = [
        "fetch_artifact",
        "run_command",
        "connection_files",
        "write",
        "verify_client",
        "write",
        "verify_client",
    ];
    let mut draft = String::new();
    for (i, action) in steps.iter().enumerate() {
        let (socket, _) = listener.accept().await.unwrap();
        let mut input = BufReader::new(socket);
        let mut length = None;
        loop {
            let mut line = String::new();
            assert!(input.read_line(&mut line).await.unwrap() > 0);
            if line == "\r\n" {
                break;
            }
            if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                length = Some(n.trim().parse::<usize>().unwrap());
            }
        }
        let mut body = vec![0; length.unwrap()];
        input.read_exact(&mut body).await.unwrap();
        let req: Value = serde_json::from_slice(&body).unwrap();
        let tools = req["tools"].as_array().expect("Pi 未注册 Skill 工具");
        for name in [
            "run_command",
            "read",
            "write",
            "edit",
            "fetch_artifact",
            "connection_files",
            "verify_client",
        ] {
            assert!(
                tools.iter().any(|t| t["function"]["name"] == name),
                "missing {name}"
            );
        }
        assert!(!req.to_string().contains("example-test-only"));
        let last = req["messages"].as_array().unwrap().last().unwrap();
        let call = match *action {
            "fetch_artifact" => json!({}),
            "run_command" => {
                let data: Value = serde_json::from_str(last["content"].as_str().unwrap()).unwrap();
                let source = data["file"].as_str().unwrap();
                let quote = |value: &str| {
                    if cfg!(windows) {
                        format!("'{}'", value.replace('\'', "''"))
                    } else {
                        format!("'{}'", value.replace('\'', "'\\''"))
                    }
                };
                let command = if cfg!(windows) {
                    format!(
                        "Copy-Item -LiteralPath {} -Destination {}; Write-Output pi-shell-fixture",
                        quote(source),
                        quote(product.to_str().unwrap())
                    )
                } else {
                    format!(
                        "cp {} {} && chmod +x {} && echo pi-shell-fixture",
                        quote(source),
                        quote(product.to_str().unwrap()),
                        quote(product.to_str().unwrap())
                    )
                };
                json!({"command":command})
            }
            "connection_files" => {
                assert!(last.to_string().contains("pi-shell-fixture"));
                json!({})
            }
            "write" => {
                if i == 3 {
                    let info: Value =
                        serde_json::from_str(last["content"].as_str().unwrap()).unwrap();
                    draft = info["drafts"][0].as_str().unwrap().into();
                    assert!(std::path::Path::new(&draft).starts_with(workspace));
                } else {
                    assert!(last.to_string().contains("probeModel"), "{last}");
                    let restored: Value = serde_json::from_slice(
                        &fs::read(product.parent().unwrap().join(".claude/settings.json")).unwrap(),
                    )
                    .unwrap();
                    assert_eq!(restored["apiKeyHelper"], "old-helper");
                    assert_eq!(restored["env"]["ANTHROPIC_API_KEY"], "previous-test-key");
                    assert_eq!(restored["env"]["PLUGIN_SETTING"], "added");
                    assert!(restored["env"].get("ANTHROPIC_AUTH_TOKEN").is_none());
                }
                let config = json!({"model":if i == 3 {"old-model"} else {"gpt-target"},"$schema":"https://json.schemastore.org/claude-code-settings.json","env":{"ANTHROPIC_BASE_URL":"https://token-matrix.com","ANTHROPIC_AUTH_TOKEN":"<YOUR_API_KEY>","CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC":"1"}});
                json!({"path":draft, "content":config.to_string()})
            }
            _ if i == 4 => json!({"program":product}),
            _ => json!({"program":product,"candidate":1}),
        };
        let arguments = call.to_string();
        let chunk = |delta: Value, stop: Value| json!({"model":"gpt-pi","id":format!("step-{i}"),"object":"chat.completion.chunk","created":1,"choices":[{"index":0,"delta":delta,"finish_reason":stop}]});
        let first = chunk(
            json!({"role":"assistant","tool_calls":[{"index":0,"id":format!("call_{i}"),"type":"function","function":{"name":action,"arguments":arguments}}]}),
            Value::Null,
        );
        let last = chunk(json!({}), json!("tool_calls"));
        let sse = format!("data: {first}\n\ndata: {last}\n\ndata: [DONE]\n\n");
        input.get_mut().write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{sse}",sse.len()).as_bytes()).await.unwrap();
    }
}

// 独立运行的线上回归。仅开发者显式指定现有应用数据目录时使用本机保存的 Key。
#[cfg(all(dev, debug_assertions))]
#[tokio::test]
#[ignore = "真实 Token Matrix 调用；需显式指定 AGENT_INIT_LIVE_GEMINI_DATA"]
async fn live_gemini_with_saved_profile() {
    let Some(data) = std::env::var_os("AGENT_INIT_LIVE_GEMINI_DATA") else {
        return;
    };
    let exe = std::env::current_exe().unwrap();
    let setup =
        super::Setup::new(data.into(), exe.parent().unwrap().parent().unwrap().into()).unwrap();
    let snapshot = setup
        .start("gemini", "gemini", Some("cli"))
        .await
        .expect("启动真实 Gemini 安装任务");
    let job = setup.job(snapshot["id"].as_str().unwrap()).await.unwrap();
    tokio::time::timeout(Duration::from_secs(1800), async {
        while job.status() == "running" {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(job.status(), "ready", "{}", job.snapshot());
}

#[tokio::test]
#[ignore = "需要当前平台的随包 Pi 和 npm"]
async fn pi_runtime_checks_codex_and_gemini_connections() {
    let exe = std::env::current_exe().unwrap();
    let binary = pi::binary_path(exe.parent().unwrap().parent().unwrap());
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("tests/fixtures/pi-clients.mjs");
    let status = tokio::process::Command::new(binary)
        .env("BUN_BE_BUN", "1")
        .arg(fixture)
        .status()
        .await
        .unwrap();
    assert!(status.success());
}
