use super::{
    Diagnostics,
    catalog::{Bundle, ResolvedSkill, Target},
    install::Installation,
    models::PiModel,
    pi,
    task::{Checkpoint, Job},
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
    let skill = super::catalog::local::target(&sources, "gemini", &log).unwrap();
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
    install.download(&log).await.unwrap();
    install.install(&log).await.unwrap();
    assert!(install.detected().unwrap());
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

    // 同一安装任务经过真实 Pi RPC、真实 Gemini 400 和真实 Gemini 的备用协议调用。
    let exe = std::env::current_exe().unwrap();
    let binary = pi::binary_path(exe.parent().unwrap().parent().unwrap());
    let pi_listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let pi_url = format!("http://{}/v1", pi_listener.local_addr().unwrap());
    let selection = PiModel {
        pi: "gpt-fixture",
        pi_api: "openai-completions",
    };
    let (ws, _) = pi::prepare(&binary, &skill, &selection, "fixture-local-only", &pi_url).unwrap();
    let job = Job::new(
        install,
        ws,
        selection.pi.into(),
        binary,
        skill.bundle.instructions,
        vec![json!({"candidate":1,"model":"gpt-fixture"})],
        Arc::new(log),
    );
    let decisions = serve_pi_steps(
        &pi_listener,
        &job,
        &[
            "detect",
            "configure",
            "verify",
            "inspect",
            "configure",
            "verify",
        ],
        "geminiKeyGroup",
        json!({"candidate":1,"protocol":"openai-completions"}),
    );
    let gateway = async {
        gemini_gateway(&listener, "gemini", true).await;
        gemini_gateway(&listener, "openai-completions", false).await;
    };
    tokio::time::timeout(Duration::from_secs(60), async {
        tokio::join!(
            async { pi::run_skill(&job, "fixture-local-only").await.unwrap() },
            decisions,
            gateway
        );
    })
    .await
    .unwrap();
    assert_eq!(job.snapshot()["status"], "ready");
    assert_eq!(job.install.protocol(), "openai-completions");
    job.install.bind("gpt-fixture", "openai-responses").unwrap();
    job.install.configure().unwrap();
    tokio::time::timeout(Duration::from_secs(45), async {
        tokio::join!(
            async {
                job.install
                    .verify("fixture-local-only", &job.log)
                    .await
                    .unwrap()
            },
            gemini_gateway(&listener, "openai-responses", false)
        );
    })
    .await
    .unwrap();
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
            if args.iter().any(|s|s=="old-model"){
                eprintln!("fixture diagnostic stack");
                eprintln!("{}",r#"{"error":{"code":400,"message":"model_not_found example-test-only"}}"#);
                std::process::exit(1);
            }
            assert!(args.iter().any(|s|s=="gpt-target"));
            assert_eq!(std::env::var("ANTHROPIC_AUTH_TOKEN").unwrap(),"example-test-only");
            assert_eq!(std::env::var("ANTHROPIC_BASE_URL").unwrap(),"https://token-matrix.com");
            let config=std::path::PathBuf::from(std::env::var_os("CLAUDE_CONFIG_DIR").unwrap()).join("settings.json");
            assert!(std::fs::read_to_string(config).unwrap().contains("gpt-target"));
            println!("{}",r#"{"type":"result","subtype":"success","result":"OK"}"#);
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
    let instructions = include_str!("../../../skills/setup-claude/SKILL.md");
    let skill = ResolvedSkill {
        target: target.clone(),
        bundle: Bundle {
            manifest: json!({"name":"setup-claude","platform":"claude"}),
            instructions: instructions.into(),
        },
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let gateway = format!("http://{}/v1", listener.local_addr().unwrap());
    let selection = PiModel {
        pi: "gpt-pi",
        pi_api: "openai-completions",
    };
    let (ws, _) = pi::prepare(&binary, &skill, &selection, "example-test-only", &gateway).unwrap();
    let install = Installation::new(
        target,
        "claude",
        "old-model".into(),
        root.path(),
        root.path().join("profile"),
    )
    .unwrap();
    let job = Job::new(
        install,
        ws,
        "gpt-pi".into(),
        binary,
        instructions.into(),
        vec![
            json!({"candidate":1,"model":"old-model"}),
            json!({"candidate":2,"model":"gpt-target"}),
        ],
        Arc::new(Diagnostics::new(root.path())),
    );
    assert_eq!(
        job.action("install", &mut Checkpoint::default(), "example-test-only")
            .await,
        Err("prerequisiteMissing")
    );
    let server = serve_pi_steps(
        &listener,
        &job,
        &[
            "verify",
            "inspect",
            "settle",
            "detect",
            "download",
            "install",
            "configure",
            "verify",
            "inspect",
            "configure",
            "verify",
        ],
        "probeModel",
        json!({"candidate":2}),
    );
    let run = async { pi::run_skill(&job, "example-test-only").await.unwrap() };
    tokio::time::timeout(Duration::from_secs(40), async { tokio::join!(run, server) })
        .await
        .unwrap();
    assert_eq!(job.snapshot()["status"], "ready");
    assert!(job.install.detected().unwrap());
    assert_eq!(job.snapshot()["installed"], true);
    assert_eq!(
        job.install.verify("rejected-test-key", &job.log).await,
        Err("clientExit")
    );
    assert!(job.install.detected().unwrap());
}

async fn serve_pi_steps(
    listener: &tokio::net::TcpListener,
    _job: &Job,
    steps: &[&str],
    cause: &str,
    replacement: Value,
) {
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
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0]["function"]["name"], "setup_action");
        assert!(req["messages"].to_string().contains("setup_action"));
        assert!(!req.to_string().contains("example-test-only"));
        assert!(!req.to_string().contains("fixture-local-only"));
        let mut call = json!({"action":action});
        assert!(
            tools[0]["function"]["parameters"]["properties"]
                .get("taskId")
                .is_none()
        );
        if *action == "inspect" && i > 0 && steps[i - 1] == "verify" && i > 1 {
            let last = req["messages"].as_array().unwrap().last().unwrap();
            assert_eq!(last["role"], "tool");
            let content = last["content"].to_string();
            assert!(
                content.contains(cause)
                    && content.contains("allowedActions")
                    && content.contains("lastClientProbe")
            );
        }
        if i > 0 && steps[i - 1] == "inspect" && *action == "configure" && i > 3 {
            let last = req["messages"].as_array().unwrap().last().unwrap();
            assert!(last["content"].to_string().contains("verifiedInstallation"));
            for (k, v) in replacement.as_object().unwrap() {
                call[k] = v.clone();
            }
        }
        if i == 1 && steps[0] == "verify" {
            assert!(req["messages"].to_string().contains("prerequisiteMissing"));
        }
        if *action == "settle" {
            let chunk = json!({"model":"gpt-pi","id":"premature","object":"chat.completion.chunk","created":1,
                "choices":[{"index":0,"delta":{"role":"assistant","content":"已完成。"},"finish_reason":"stop"}]});
            let body = format!("data: {chunk}\n\ndata: [DONE]\n\n");
            input.get_mut().write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes()).await.unwrap();
            continue;
        }
        if i > 0 && steps[i - 1] == "settle" {
            assert!(
                req["messages"]
                    .to_string()
                    .contains("实际客户端仍未通过验证")
            );
        }
        let arguments = call.to_string();
        let chunk = |delta: Value, stop: Value| json!({"model":"gpt-pi","id":format!("step-{i}"),"object":"chat.completion.chunk","created":1,"choices":[{"index":0,"delta":delta,"finish_reason":stop}]});
        let first = chunk(
            json!({"role":"assistant","tool_calls":[{"index":0,"id":format!("call_{i}"),"type":"function","function":{"name":"setup_action","arguments":arguments}}]}),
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
        .start("gemini", None)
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
