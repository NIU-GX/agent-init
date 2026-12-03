use super::*;
use std::sync::atomic::AtomicUsize;
use tokio::sync::Notify;

pub struct Temp(pub PathBuf);
impl Temp {
    pub fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "agent-init-tools-test-{}-{}",
            std::process::id(),
            NEXT_TASK.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct FakeHost {
    terminal_registered: AtomicBool,
    terminal_required: AtomicBool,
    registration_failed: AtomicBool,
    existing: Mutex<Vec<Candidate>>,
    calls: Mutex<Vec<(ToolId, PathBuf)>>,
    failed: AtomicBool,
    old: AtomicBool,
    bad_installed: AtomicBool,
    hold_verification: AtomicBool,
    verification_started: Notify,
    verification_release: Notify,
}
impl FakeHost {
    fn new() -> Self {
        Self {
            terminal_registered: AtomicBool::new(false),
            terminal_required: AtomicBool::new(false),
            registration_failed: AtomicBool::new(false),
            existing: Mutex::new(vec![]),
            calls: Mutex::new(vec![]),
            failed: AtomicBool::new(false),
            old: AtomicBool::new(false),
            bad_installed: AtomicBool::new(false),
            hold_verification: AtomicBool::new(false),
            verification_started: Notify::new(),
            verification_release: Notify::new(),
        }
    }
}
#[async_trait]
impl Host for FakeHost {
    fn terminal_ready(&self, _: &Path) -> Result<bool> {
        Ok(!self.terminal_required.load(Ordering::SeqCst)
            || self.terminal_registered.load(Ordering::SeqCst))
    }
    fn register_terminal(&self, _: &Path) -> Result<()> {
        if self.registration_failed.load(Ordering::SeqCst) {
            return Err("终端入口配置失败".into());
        }
        self.terminal_registered.store(true, Ordering::SeqCst);
        Ok(())
    }
    fn candidates(&self, _: ToolId) -> Result<Vec<Candidate>> {
        Ok(self.existing.lock().unwrap().clone())
    }
    async fn version(&self, tool: ToolId, candidate: &Candidate) -> Result<String> {
        self.calls
            .lock()
            .unwrap()
            .push((tool, candidate.path.clone()));
        if candidate.source == "managed" && self.hold_verification.load(Ordering::SeqCst) {
            self.verification_started.notify_one();
            self.verification_release.notified().await;
        }
        if self.failed.load(Ordering::SeqCst) {
            return Err("工具版本查询超时，请重试".into());
        }
        if (candidate.source == "existing" && self.old.load(Ordering::SeqCst))
            || self.bad_installed.load(Ordering::SeqCst)
        {
            return Ok("0.1.0".into());
        }
        Ok(match tool {
            ToolId::Claude => "2.1.334",
            ToolId::Codex => "0.173.0",
        }
        .into())
    }
}
struct FakeSource {
    calls: AtomicUsize,
    corrupt: AtomicBool,
    hold: AtomicBool,
    unknown_total: AtomicBool,
    started: Notify,
    release: Notify,
}
impl FakeSource {
    fn new() -> Self {
        Self {
            calls: AtomicUsize::new(0),
            corrupt: AtomicBool::new(false),
            hold: AtomicBool::new(false),
            unknown_total: AtomicBool::new(false),
            started: Notify::new(),
            release: Notify::new(),
        }
    }
}
const BINARY: &[u8] = b"fixture-tool-binary-not-executable";
fn payload(archive: bool) -> Vec<u8> {
    if !archive {
        return BINARY.to_vec();
    }
    let encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut builder = tar::Builder::new(encoder);
    let mut header = tar::Header::new_gnu();
    header.set_size(BINARY.len() as u64);
    header.set_mode(0o755);
    header.set_cksum();
    builder
        .append_data(&mut header, "codex-fixture.exe", BINARY)
        .unwrap();
    builder.into_inner().unwrap().finish().unwrap()
}
#[async_trait]
impl Source for FakeSource {
    async fn artifact(&self, tool: ToolId) -> Result<catalog::Artifact> {
        use sha2::{Digest, Sha256};
        self.calls.fetch_add(1, Ordering::SeqCst);
        let archive = tool == ToolId::Codex;
        let bytes = payload(archive);
        Ok(catalog::Artifact {
            version: match tool {
                ToolId::Claude => "2.1.334",
                ToolId::Codex => "0.173.0",
            }
            .into(),
            url: "fixture://isolated".into(),
            checksum: format!("{:x}", Sha256::digest(&bytes)),
            size: bytes.len() as u64,
            member: if archive {
                "codex-fixture.exe"
            } else {
                "fixture"
            }
            .into(),
            archive,
        })
    }
    async fn download(
        &self,
        artifact: &catalog::Artifact,
        output: &Path,
        progress: &Progress,
    ) -> Result<()> {
        progress.download(
            12,
            if self.unknown_total.load(Ordering::SeqCst) {
                None
            } else {
                Some(artifact.size)
            },
        );
        self.started.notify_one();
        if self.hold.load(Ordering::SeqCst) {
            tokio::select! { _ = self.release.notified() => (), _ = progress.wait_cancel() => return Err("已取消安装".into()) }
        }
        let data = if self.corrupt.load(Ordering::SeqCst) {
            b"corrupted".to_vec()
        } else {
            payload(artifact.archive)
        };
        fs::write(output, data).unwrap();
        Ok(())
    }
}
fn setup(allowed: [bool; 2]) -> (Temp, Tools, Arc<FakeHost>, Arc<FakeSource>) {
    let temp = Temp::new();
    let host = Arc::new(FakeHost::new());
    let source = Arc::new(FakeSource::new());
    let tools =
        Tools::with_dependencies(temp.0.clone(), allowed, host.clone(), source.clone()).unwrap();
    (temp, tools, host, source)
}
fn send(tools: &Tools, tool: ToolId, action: Action) -> Result<Snapshot> {
    tools.request(Request { tool, action })
}
async fn done(tools: &Tools, tool: ToolId) -> Snapshot {
    for _ in 0..1000 {
        let snapshot = tools.snapshot(tool);
        if !snapshot.active {
            return snapshot;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("task did not finish")
}
async fn missing(tools: &Tools, tool: ToolId) {
    send(tools, tool, Action::Detect {}).unwrap();
    assert_eq!(done(tools, tool).await.status, Status::Missing);
}

#[tokio::test]
async fn existing_installation_is_reused_and_failures_are_not_missing() {
    let (_temp, tools, host, source) = setup([true, true]);
    host.existing.lock().unwrap().push(Candidate::native(
        PathBuf::from("existing path/claude"),
        "existing",
    ));
    send(&tools, ToolId::Claude, Action::Detect {}).unwrap();
    let result = done(&tools, ToolId::Claude).await;
    assert_eq!(result.status, Status::Found);
    assert!(!result.can_install);
    assert!(send(&tools, ToolId::Claude, Action::Install {}).is_err());
    assert_eq!(source.calls.load(Ordering::SeqCst), 0);
    host.old.store(true, Ordering::SeqCst);
    send(&tools, ToolId::Claude, Action::Detect {}).unwrap();
    assert_eq!(
        done(&tools, ToolId::Claude).await.status,
        Status::Incompatible
    );
    host.failed.store(true, Ordering::SeqCst);
    send(&tools, ToolId::Claude, Action::Detect {}).unwrap();
    let result = done(&tools, ToolId::Claude).await;
    assert_eq!(result.status, Status::Failed);
    assert!(!result.can_install);
    assert!(result.message.contains("超时"));
}

#[tokio::test]
async fn protection_rejects_all_codex_operations_without_host_or_source_calls() {
    let (temp, tools, host, source) = setup([true, false]);
    for action in [
        Action::Detect {},
        Action::Install {},
        Action::Snapshot {},
        Action::Cancel { task_id: 0 },
    ] {
        assert_eq!(
            send(&tools, ToolId::Codex, action).unwrap().status,
            Status::Protected
        );
    }
    assert!(host.calls.lock().unwrap().is_empty());
    assert_eq!(source.calls.load(Ordering::SeqCst), 0);
    assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 0);
}

#[tokio::test]
async fn both_tools_install_in_isolation_and_keep_original_cli() {
    for tool in [ToolId::Claude, ToolId::Codex] {
        let (temp, tools, host, _) = setup([true, true]);
        let original = temp.0.join("original-cli");
        fs::write(&original, b"keep-me").unwrap();
        host.existing
            .lock()
            .unwrap()
            .push(Candidate::native(original.clone(), "existing"));
        host.old.store(true, Ordering::SeqCst);
        send(&tools, tool, Action::Detect {}).unwrap();
        assert_eq!(done(&tools, tool).await.status, Status::Incompatible);
        send(&tools, tool, Action::Install {}).unwrap();
        let result = done(&tools, tool).await;
        assert_eq!(result.status, Status::Installed, "{}", result.message);
        assert_eq!(result.message, "已安装，服务未验证");
        assert!(Path::new(result.path.as_ref().unwrap()).starts_with(&temp.0));
        assert_eq!(fs::read(&original).unwrap(), b"keep-me");
        assert_eq!(result.existing_path.as_deref(), original.to_str());
        assert!(!temp.0.join("staging").join(tool.id()).exists());
        send(&tools, tool, Action::Detect {}).unwrap();
        assert_eq!(done(&tools, tool).await.status, Status::Found);
    }
}

#[tokio::test]
async fn corrupted_download_is_not_executed_and_can_retry_for_both_tools() {
    for tool in [ToolId::Claude, ToolId::Codex] {
        let (temp, tools, host, source) = setup([true, true]);
        missing(&tools, tool).await;
        source.corrupt.store(true, Ordering::SeqCst);
        send(&tools, tool, Action::Install {}).unwrap();
        let result = done(&tools, tool).await;
        assert_eq!(result.status, Status::Failed);
        assert!(result.message.contains("SHA-256"));
        assert!(host.calls.lock().unwrap().is_empty());
        assert!(!temp.0.join("installs").exists());
        assert!(!temp.0.join("staging").join(tool.id()).exists());
        source.corrupt.store(false, Ordering::SeqCst);
        send(&tools, tool, Action::Install {}).unwrap();
        assert_eq!(done(&tools, tool).await.status, Status::Installed);
    }
}

#[tokio::test]
async fn cancellation_unknown_length_and_task_lock_are_real_and_retryable() {
    for tool in [ToolId::Claude, ToolId::Codex] {
        let (temp, tools, _, source) = setup([true, true]);
        missing(&tools, tool).await;
        source.hold.store(true, Ordering::SeqCst);
        source.unknown_total.store(true, Ordering::SeqCst);
        let first = send(&tools, tool, Action::Install {}).unwrap();
        source.started.notified().await;
        let live = tools.snapshot(tool);
        assert_eq!(live.downloaded, 12);
        assert_eq!(live.total, None);
        assert!(send(&tools, tool, Action::Install {}).is_err());
        assert!(send(&tools, tool, Action::Detect {}).is_err());
        assert!(
            send(
                &tools,
                tool,
                Action::Cancel {
                    task_id: first.task_id + 1
                }
            )
            .is_err()
        );
        assert_eq!(
            send(
                &tools,
                tool,
                Action::Cancel {
                    task_id: first.task_id
                }
            )
            .unwrap()
            .status,
            Status::Stopping
        );
        assert_eq!(done(&tools, tool).await.status, Status::Cancelled);
        assert!(!temp.0.join("staging").join(tool.id()).exists());
        source.hold.store(false, Ordering::SeqCst);
        send(&tools, tool, Action::Install {}).unwrap();
        assert_eq!(done(&tools, tool).await.status, Status::Installed);
    }
}

#[tokio::test]
async fn version_mismatch_never_commits_and_verified_cache_survives_retry() {
    let (temp, tools, host, source) = setup([true, true]);
    missing(&tools, ToolId::Claude).await;
    host.bad_installed.store(true, Ordering::SeqCst);
    send(&tools, ToolId::Claude, Action::Install {}).unwrap();
    let result = done(&tools, ToolId::Claude).await;
    assert_eq!(result.status, Status::Failed);
    assert!(result.message.contains("版本验证失败"));
    assert!(!temp.0.join("installs").exists());
    host.bad_installed.store(false, Ordering::SeqCst);
    source.corrupt.store(true, Ordering::SeqCst);
    send(&tools, ToolId::Claude, Action::Install {}).unwrap();
    assert_eq!(done(&tools, ToolId::Claude).await.status, Status::Installed);
}

#[tokio::test]
async fn cancel_during_verification_waits_for_safe_stop_without_committing() {
    let (temp, tools, host, _) = setup([true, true]);
    missing(&tools, ToolId::Claude).await;
    host.hold_verification.store(true, Ordering::SeqCst);
    let task = send(&tools, ToolId::Claude, Action::Install {}).unwrap();
    host.verification_started.notified().await;
    let result = send(
        &tools,
        ToolId::Claude,
        Action::Cancel {
            task_id: task.task_id,
        },
    )
    .unwrap();
    assert_eq!(result.status, Status::Stopping);
    assert!(result.active);
    host.verification_release.notify_one();
    let result = done(&tools, ToolId::Claude).await;
    assert_eq!(result.status, Status::Cancelled);
    assert!(!temp.0.join("installs").exists());
    assert!(!temp.0.join("staging/claude").exists());
}

#[tokio::test]
async fn terminal_registration_failure_repairs_existing_binary_without_redownload() {
    let (_temp, tools, host, source) = setup([true, false]);
    host.terminal_required.store(true, Ordering::SeqCst);
    host.registration_failed.store(true, Ordering::SeqCst);
    missing(&tools, ToolId::Claude).await;
    send(&tools, ToolId::Claude, Action::Install {}).unwrap();
    let result = done(&tools, ToolId::Claude).await;
    assert_eq!(result.status, Status::Failed);
    assert!(Path::new(result.path.as_ref().unwrap()).is_file());
    assert!(!result.terminal_ready);
    host.registration_failed.store(false, Ordering::SeqCst);
    send(&tools, ToolId::Claude, Action::Detect {}).unwrap();
    let detected = done(&tools, ToolId::Claude).await;
    assert_eq!(detected.status, Status::Found);
    assert!(detected.can_install);
    send(&tools, ToolId::Claude, Action::Install {}).unwrap();
    let result = done(&tools, ToolId::Claude).await;
    assert_eq!(result.status, Status::Installed);
    assert!(result.terminal_ready);
    assert!(!result.can_install);
    assert_eq!(source.calls.load(Ordering::SeqCst), 1);
}

#[cfg(windows)]
#[tokio::test]
#[ignore = "explicit authorized repair: registers only the existing managed Claude user PATH entry"]
async fn repair_local_claude_terminal() {
    let root =
        PathBuf::from(std::env::var_os("APPDATA").unwrap()).join("com.agentinit.app/tools-v1");
    let candidates = host::managed_candidates(&root, ToolId::Claude).unwrap();
    let candidate = candidates.first().expect("managed Claude is not installed");
    let version = SystemHost.version(ToolId::Claude, candidate).await.unwrap();
    assert!(catalog::compatible(ToolId::Claude, &version));
    terminal::register(&candidate.path).unwrap();
    assert!(terminal::ready(&candidate.path).unwrap());
    println!(
        "Claude terminal entry registered: {} version={version}",
        candidate.path.display()
    );
}

#[test]
fn interrupted_staging_is_cleaned_without_promoting_files() {
    let temp = Temp::new();
    let staging = temp.0.join("staging/claude");
    fs::create_dir_all(&staging).unwrap();
    fs::write(staging.join("download.part"), b"partial").unwrap();
    Tools::with_dependencies(
        temp.0.clone(),
        [true, false],
        Arc::new(FakeHost::new()),
        Arc::new(FakeSource::new()),
    )
    .unwrap();
    assert!(!staging.exists());
    assert!(!temp.0.join("installs").exists());
}

#[test]
fn requests_do_not_accept_arbitrary_commands_paths_or_urls() {
    for text in [
        r#"{"tool":"shell","action":{"type":"detect"}}"#,
        r#"{"tool":"claude","action":{"type":"install","url":"https://evil"}}"#,
        r#"{"tool":"claude","action":{"type":"install"},"path":"C:/tools"}"#,
        r#"{"tool":"codex","action":{"type":"exec","command":"rm"}}"#,
    ] {
        assert!(serde_json::from_str::<Request>(text).is_err(), "{text}");
    }
}

#[test]
fn unsafe_archive_members_and_outside_cleanup_are_rejected() {
    let temp = Temp::new();
    let outside = Temp::new();
    assert!(storage::remove_owned(&temp.0, &outside.0).is_err());
    assert!(storage::ensure_owned(&temp.0, &temp.0.join("../other")).is_err());
    let path = temp.0.join("bad.tar.gz");
    let encoder = flate2::write::GzEncoder::new(
        fs::File::create(&path).unwrap(),
        flate2::Compression::fast(),
    );
    let mut builder = tar::Builder::new(encoder);
    let mut header = tar::Header::new_gnu();
    header.set_size(3);
    header.set_mode(0o755);
    header.set_entry_type(tar::EntryType::Symlink);
    header.set_link_name("../../outside").unwrap();
    header.set_cksum();
    builder
        .append_data(&mut header, "codex", &b"bad"[..])
        .unwrap();
    builder.into_inner().unwrap().finish().unwrap();
    let artifact = catalog::Artifact {
        version: "0.173.0".into(),
        url: "fixture:".into(),
        checksum: "".into(),
        size: 0,
        member: "codex".into(),
        archive: true,
    };
    assert!(storage::extract(&path, &artifact, &temp.0.join("out")).is_err());
    assert!(!temp.0.join("out").exists());
    // 直接构造恶意 header，绕过 tar::Builder 对路径的预检查，验证安装器自身拒绝路径穿越。
    let encoder = flate2::write::GzEncoder::new(
        fs::File::create(&path).unwrap(),
        flate2::Compression::fast(),
    );
    let mut builder = tar::Builder::new(encoder);
    let mut header = tar::Header::new_gnu();
    header.as_mut_bytes()[..10].copy_from_slice(b"../outside");
    header.set_size(3);
    header.set_mode(0o755);
    header.set_cksum();
    builder.append(&header, &b"bad"[..]).unwrap();
    builder.into_inner().unwrap().finish().unwrap();
    assert!(storage::extract(&path, &artifact, &temp.0.join("out")).is_err());
}

#[tokio::test]
async fn real_process_adapter_handles_spaces_timeout_and_failure_without_cli() {
    let executable = std::env::current_exe().unwrap();
    let candidate = Candidate {
        runner: executable.clone(),
        path: executable,
        source: "fixture",
        prefix: vec![
            "--ignored".into(),
            "--exact".into(),
            "tools::tests::version_child".into(),
            "--nocapture".into(),
            "--".into(),
        ],
    };
    assert_eq!(
        host::run_version(ToolId::Claude, &candidate, Duration::from_secs(5))
            .await
            .unwrap(),
        "2.1.334"
    );
    assert!(
        host::run_version(ToolId::Claude, &candidate, Duration::from_millis(1))
            .await
            .is_err()
    );
    let bad = Candidate::native(PathBuf::from("nonexistent path/fixture-binary"), "fixture");
    assert!(
        host::run_version(ToolId::Claude, &bad, Duration::from_secs(1))
            .await
            .is_err()
    );
}
#[test]
#[ignore = "only launched by the process adapter test, never a real CLI"]
fn version_child() {
    std::thread::sleep(Duration::from_millis(100));
    println!("2.1.334 (Claude Code)");
}

#[tokio::test]
#[ignore = "explicit opt-in: Claude path/version only; never detects or invokes Codex"]
async fn local_claude_read_only() {
    let host = SystemHost;
    let candidates = host.candidates(ToolId::Claude).unwrap();
    assert!(!candidates.is_empty(), "Claude not found");
    for candidate in candidates {
        if let Ok(version) = host.version(ToolId::Claude, &candidate).await {
            println!(
                "Claude path={} version={} compatible={}",
                candidate.path.display(),
                version,
                catalog::compatible(ToolId::Claude, &version)
            );
            assert!(catalog::compatible(ToolId::Claude, &version));
            return;
        }
    }
    panic!("Claude version check failed")
}
