use super::{
    Diagnostics,
    catalog::{Bundle, ResolvedSkill},
    models::PiModel,
    pi,
    task::Job,
};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Stdio, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
};

const KEY: &str = "example-fixture-key-only";
const SKILL: &str = "---\nname: setup-claude\ndescription: 安装链路回归\n---\nfixture-probe-v1：读取任务上下文，写入并编辑客户端配置，再用配置好的客户端验证挑战，最后写入结果。";

async fn check_install(scenario: &str) {
    let root = tempfile::tempdir().unwrap();
    let exe = std::env::current_exe().unwrap();
    let binary = pi::binary_path(exe.parent().unwrap().parent().unwrap());
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/pi-clients.mjs");
    let mut server = Command::new("node")
        .arg(fixture)
        .arg("serve")
        .arg(root.path())
        .arg(scenario)
        .env("TOKEN_MATRIX_API_KEY", KEY)
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut url = String::new();
    BufReader::new(server.stdout.take().unwrap())
        .read_line(&mut url)
        .await
        .unwrap();
    assert!(url.starts_with("http://127.0.0.1:"));
    let skill = ResolvedSkill {
        target: serde_json::from_value(json!({"os":std::env::consts::OS,"arch":"x64","kind":"cli",
            "product":"claude-code","version":"1.0.0","connection":{"baseUrl":"https://token-matrix.com","protocol":"messages"}})).unwrap(),
        bundle: Bundle { manifest: json!({"name":"setup-claude","platform":"claude"}), instructions: SKILL.into() },
    };
    let selection = PiModel {
        pi: "gpt-pi",
        pi_api: "openai-completions",
    };
    let (workspace, _) = pi::prepare(
        &binary,
        &skill,
        &selection,
        KEY,
        &format!("{}/v1", url.trim()),
    )
    .unwrap();
    fs::write(workspace.path().join("client-model.json"), json!({"model":"fixture-target","protocol":"messages","baseUrl":"https://token-matrix.com"}).to_string()).unwrap();
    let job = Job::new(
        "claude".into(),
        skill.target,
        root.path().into(),
        workspace,
        "gpt-pi".into(),
        binary,
        SKILL.into(),
        vec![json!({"candidate":1,"model":"fixture-target","family":"claude"})],
        Arc::new(Diagnostics::new(root.path())),
    );
    let outcome = tokio::time::timeout(Duration::from_secs(75), pi::run_skill(&job, KEY))
        .await
        .unwrap();
    server.kill().await.unwrap();
    let logs = job.log.report(KEY);
    if matches!(scenario, "retryScript" | "retryExhausted") {
        assert_eq!(logs.matches("[skill.retry]").count(), 1);
        if scenario == "retryExhausted" {
            assert_eq!(outcome, Err("recoveryScriptChanged"));
            assert!(!root.path().join("credential").exists());
            return;
        }
    }
    for expected in [
        &format!("任务={}", job.id),
        "开始 run_command，用途=checkDigest，方式=直接执行",
        "结束 run_command",
        "退出码=0",
        "退出码=7，错误线索=权限不足",
        "耗时=",
    ] {
        assert!(logs.contains(expected), "缺少诊断记录 {expected}");
    }
    // 失败命令的输出、模型回复和回执写入日志，本次 Key 一律隐藏。
    for expected in [
        "[skill.input]",
        "[skill.llm]",
        "标准错误=\"EACCES private-fixture-detail",
    ] {
        assert!(logs.contains(expected), "缺少诊断记录 {expected}");
    }
    assert!(!logs.contains(KEY));
    let failure = match scenario {
        "restoreConflict" => Some(("detect", "restoreConflict", "恢复操作")),
        "updatePermission" => Some(("upgrade", "updatePermission", "更高权限")),
        "probeResponse" => Some(("upgrade", "probeResponse", "客户端连接验证")),
        "unknownCause" => Some(("upgrade", "skillIncomplete", "升级步骤未完成")),
        _ => None,
    };
    if let Some((phase, code, reason)) = failure {
        assert_eq!(outcome, Err(code));
        let snapshot = job.snapshot();
        assert_eq!(snapshot["status"], "failed");
        assert_eq!(snapshot["phase"], phase);
        assert!(snapshot["message"].as_str().unwrap().contains(reason));
        assert!(logs.contains(&format!("步骤={phase}，错误码={code}")));
        assert!(logs.contains(&format!("安装返回={code}，存在待恢复记录=false")));
        assert!(!snapshot.to_string().contains("private-fixture-cause"));
        if scenario == "unknownCause" {
            assert!(logs.contains(
                "开始 setup_failure，参数=\"{\\\"cause\\\":\\\"private-fixture-cause\\\"}\""
            ));
        } else {
            assert!(!logs.contains("private-fixture-cause"));
        }
        return;
    }
    let trace: Value = serde_json::from_slice(
        &fs::read(root.path().join("trace.json")).expect("模型必须走完工具调用"),
    )
    .unwrap();
    assert_eq!(trace["requested"], scenario != "shell");
    assert_eq!(trace["wroteResult"], true);
    assert!(job.workspace.path().join("skill-result.json").is_file());
    let record = super::installed::Installed::load(root.path(), "claude").unwrap();
    if matches!(scenario, "success" | "retryScript") {
        outcome.unwrap();
        assert!(logs.contains("[skill.probe]") && logs.contains("首次标准输出="));
        assert_eq!(job.status(), "ready");
        let record = record.unwrap();
        record.entry.validate().unwrap();
        assert_eq!(record.entry.model, "fixture-target");
        assert_eq!(record.family, "claude");
        assert!(
            !fs::read_to_string(root.path().join("installed-claude.json"))
                .unwrap()
                .contains(KEY)
        );
    } else {
        assert_eq!(outcome, Err("probeResponse"));
        assert_ne!(job.status(), "ready");
        assert!(record.is_none());
    }
}

#[tokio::test]
#[ignore = "需要已准备的官方 Pi 和 Node"]
async fn reports_upgrade_failure_without_exposing_arbitrary_causes() {
    for scenario in ["updatePermission", "probeResponse", "unknownCause"] {
        check_install(scenario).await;
    }
}

#[tokio::test]
#[ignore = "需要已准备的官方 Pi 和 Node"]
async fn reports_restore_conflict_in_detection() {
    check_install("restoreConflict").await;
}

#[tokio::test]
#[ignore = "需要已准备的官方 Pi 和 Node"]
async fn official_pi_executes_bound_client() {
    check_install("success").await;
}

#[tokio::test]
#[ignore = "需要已准备的官方 Pi 和 Node"]
async fn shell_output_cannot_prove_install() {
    check_install("shell").await;
}

#[tokio::test]
#[ignore = "需要已准备的官方 Pi 和 Node"]
async fn partial_challenge_cannot_prove_install() {
    check_install("substring").await;
}

#[tokio::test]
#[ignore = "需要已准备的官方 Pi 和 Node"]
async fn retries_changed_recovery_script_once_in_the_same_job() {
    check_install("retryScript").await;
    check_install("retryExhausted").await;
}
