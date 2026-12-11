use std::{
    collections::{HashMap, VecDeque},
    fmt,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

const RECENT_LINES: usize = 1024;
const REPORT_BYTES: usize = 192 * 1024;
// 模型输入输出和命令输出按条截断后写入，本地保留当前与上一份各 2 MiB。
const MAX_BYTES: u64 = 2 * 1024 * 1024;

pub struct Diagnostics {
    pub(super) file: PathBuf,
    recent: Mutex<VecDeque<String>>,
    models: Mutex<HashMap<(String, String), ReportModels>>,
}

#[derive(Default, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ReportModels {
    pub pi_model: Option<String>,
    pub client_model: Option<String>,
}

impl Diagnostics {
    pub fn new(app_data: &Path) -> Self {
        let file = app_data.join("logs").join("setup.log");
        if cfg!(debug_assertions) {
            let _ = writeln!(io::stderr(), "[setup] 日志文件 {}", file.display());
        }
        Self {
            file,
            recent: Mutex::default(),
            models: Mutex::default(),
        }
    }

    // 外部文本（模型输入输出、命令及其输出、错误正文）须先经 excerpt 脱敏、截断并转义为单行。
    pub fn write(&self, level: &str, stage: &str, message: fmt::Arguments<'_>) {
        let Ok(mut recent) = self.recent.lock() else {
            return;
        };
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let line = format!(
            "{}.{:03} {level} [{stage}] {message}\n",
            time.as_secs(),
            time.subsec_millis()
        );
        if cfg!(debug_assertions) {
            let _ = io::stderr().write_all(line.as_bytes());
        }
        if append(&self.file, line.as_bytes(), MAX_BYTES).is_err() && cfg!(debug_assertions) {
            let _ = writeln!(
                io::stderr(),
                "WARN [log.file] 写入失败，日志仍输出到开发终端"
            );
        }
        if recent.len() == RECENT_LINES {
            recent.pop_front();
        }
        recent.push_back(line);
    }

    pub(super) fn report(&self, key: &str) -> String {
        let recent = self.recent.lock().expect("诊断记录锁");
        let mut lines = Vec::new();
        let mut remaining = REPORT_BYTES;
        for line in recent.iter().rev() {
            let safe = if key.is_empty() {
                line.clone()
            } else {
                line.replace(key, "[已隐藏]")
            };
            // 整份反馈还有任务、模型和描述字段，按 JSON 转义后的字节数预留空间。
            let encoded = serde_json::to_vec(&safe).expect("日志字符串").len() - 2;
            if encoded > remaining {
                break;
            }
            remaining -= encoded;
            lines.push(safe);
        }
        lines.reverse();
        lines.concat()
    }

    pub(super) fn record_models(
        &self,
        platform: &str,
        family: &str,
        pi: &str,
        client: Option<&str>,
        key: &str,
    ) {
        let name = |model| super::models::diagnostic_name(model, key).to_owned();
        self.models.lock().expect("模型记录锁").insert(
            (platform.to_owned(), family.to_owned()),
            ReportModels {
                pi_model: Some(name(pi)),
                client_model: client.map(name),
            },
        );
    }

    pub(super) fn clear_models(&self, platform: &str, family: &str) {
        self.models
            .lock()
            .expect("模型记录锁")
            .remove(&(platform.to_owned(), family.to_owned()));
    }

    pub(super) fn clear_all_models(&self) {
        self.models.lock().expect("模型记录锁").clear();
    }

    pub(super) fn report_models(&self, platform: &str, family: &str) -> ReportModels {
        self.models
            .lock()
            .expect("模型记录锁")
            .get(&(platform.to_owned(), family.to_owned()))
            .cloned()
            .unwrap_or_default()
    }
}

const HIDDEN: &str = "[已隐藏]";

// 与 Pi 扩展的脱敏规则一致：隐藏本次 Key、常见令牌格式，并把用户主目录写作 ~。
fn redact(text: &str, key: &str) -> String {
    let mut text = if key.len() >= 5 {
        text.replace(key, HIDDEN)
    } else {
        text.to_owned()
    };
    for var in ["USERPROFILE", "HOME"] {
        let Some(home) = std::env::var_os(var) else {
            continue;
        };
        let home = home.to_string_lossy();
        let home = home.trim_end_matches(['/', '\\']);
        if home.len() > 3 {
            // JSON 文本里的 Windows 路径以双反斜杠出现。
            text = text
                .replace(&home.replace('\\', "\\\\"), "~")
                .replace(home, "~");
        }
    }
    let token = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    'scan: while !rest.is_empty() {
        let boundary = out.chars().next_back().is_none_or(|c| !token(c));
        for prefix in ["sk-", "ghp_", "gho_", "ghu_", "ghs_", "ghr_", "Bearer "] {
            if boundary && rest.starts_with(prefix) {
                let body = &rest[prefix.len()..];
                let len = body.find(|c: char| !token(c)).unwrap_or(body.len());
                if len >= 12 {
                    out.push_str(if prefix == "Bearer " { "Bearer " } else { "" });
                    out.push_str(HIDDEN);
                    rest = &body[len..];
                    continue 'scan;
                }
            }
        }
        let c = rest.chars().next().unwrap();
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// 脱敏后保留开头四分之一和结尾其余部分（错误通常在末尾），返回带引号的单行 JSON 字符串。
pub(super) fn excerpt(text: &str, key: &str, limit: usize) -> String {
    let text = redact(text, key);
    let clipped = if text.len() > limit {
        let mut head = limit / 4;
        while !text.is_char_boundary(head) {
            head -= 1;
        }
        let mut tail = text.len() - (limit - limit / 4);
        while !text.is_char_boundary(tail) {
            tail += 1;
        }
        format!(
            "{}…（省略 {} 字节）…{}",
            &text[..head],
            tail - head,
            &text[tail..]
        )
    } else {
        text
    };
    serde_json::to_string(&clipped).expect("日志字符串")
}

fn append(path: &Path, line: &[u8], limit: u64) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    match fs::metadata(path) {
        Ok(meta) if meta.len().saturating_add(line.len() as u64) > limit => {
            let previous = path.with_extension("previous.log");
            match fs::remove_file(&previous) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            fs::rename(path, previous)?;
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?
        .write_all(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_local_log_and_reports_only_current_process_with_safe_models() {
        let directory = tempfile::tempdir().unwrap();
        let first = Diagnostics::new(directory.path());
        first.write("INFO", "startup", format_args!("前次启动"));
        let current = Diagnostics::new(directory.path());
        current.write("INFO", "startup", format_args!("本次启动"));
        current.record_models(
            "codex",
            "gpt",
            "contains-secret-value",
            Some("client-1"),
            "secret-value",
        );
        assert!(
            fs::read_to_string(&current.file)
                .unwrap()
                .contains("本次启动")
        );
        let lines = current.report("secret-value");
        assert!(lines.contains("本次启动") && !lines.contains("前次启动"));
        current.record_models("codex", "claude", "other-pi", None, "secret-value");
        let models = current.report_models("codex", "gpt");
        assert_eq!(models.pi_model.as_deref(), Some("[已隐藏]"));
        assert_eq!(models.client_model.as_deref(), Some("client-1"));
        current.clear_models("codex", "gpt");
        assert!(current.report_models("codex", "gpt").pi_model.is_none());
        assert_eq!(
            current.report_models("codex", "claude").pi_model.as_deref(),
            Some("other-pi")
        );
        current.clear_all_models();
        assert!(current.report_models("codex", "claude").pi_model.is_none());
    }

    #[test]
    fn report_keeps_recent_complete_lines_within_encoded_budget() {
        let directory = tempfile::tempdir().unwrap();
        let log = Diagnostics::new(directory.path());
        let lines = [
            format!("old{}\n", "\"".repeat(REPORT_BYTES / 2)),
            "key\n".into(),
            "最新\n".into(),
        ];
        log.recent.lock().unwrap().extend(lines);
        assert_eq!(log.report("key"), "[已隐藏]\n最新\n");
    }

    #[test]
    fn excerpt_redacts_secrets_and_keeps_both_ends_on_one_line() {
        let text = "key=fixture-secret-key Authorization: Bearer abcdefghijklmnop sk-abcdefghijklmnop task-abcdefghijklmnopq\n第二行";
        let safe = excerpt(text, "fixture-secret-key", 1000);
        assert_eq!(
            safe,
            "\"key=[已隐藏] Authorization: Bearer [已隐藏] [已隐藏] task-abcdefghijklmnopq\\n第二行\""
        );
        let long = format!("开头{}结尾的错误", "中".repeat(400));
        let clipped: String = serde_json::from_str(&excerpt(&long, "", 100)).unwrap();
        assert!(clipped.starts_with("开头") && clipped.ends_with("结尾的错误"));
        assert!(clipped.contains("字节）…") && clipped.len() < 160);
    }

    #[test]
    fn rotates_and_keeps_only_current_and_previous() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("agent-init-log-{}-{nonce}", std::process::id()));
        let path = directory.join("setup.log");
        for line in [b"first\n".as_slice(), b"second\n", b"third\n"] {
            append(&path, line, 8).unwrap();
        }
        assert_eq!(fs::read(&path).unwrap(), b"third\n");
        assert_eq!(
            fs::read(path.with_extension("previous.log")).unwrap(),
            b"second\n"
        );
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 2);
        fs::remove_file(path.with_extension("previous.log")).unwrap();
        fs::remove_file(path).unwrap();
        fs::remove_dir(directory).unwrap();
    }
}
