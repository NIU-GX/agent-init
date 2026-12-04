use std::{
    collections::{HashMap, VecDeque},
    fmt,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_BYTES: u64 = 128 * 1024;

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

    // 调用方仅提供固定阶段、受控分类与数值，禁止传入外部响应或错误文本。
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
        if recent.len() == 256 {
            recent.pop_front();
        }
        recent.push_back(line);
    }

    pub(super) fn report(&self) -> String {
        self.recent
            .lock()
            .expect("诊断记录锁")
            .iter()
            .map(String::as_str)
            .collect()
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
        let lines = current.report();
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
