use std::{
    fmt,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_BYTES: u64 = 128 * 1024;

pub struct Diagnostics {
    file: Option<Mutex<PathBuf>>,
}

impl Diagnostics {
    pub fn new(app_data: &Path) -> Self {
        let file = cfg!(debug_assertions).then(|| app_data.join("logs").join("setup.log"));
        if let Some(path) = &file {
            let _ = writeln!(io::stderr(), "[setup] 开发日志文件 {}", path.display());
        }
        Self {
            file: file.map(Mutex::new),
        }
    }

    // 调用方仅提供固定阶段、受控分类与数值，禁止传入外部响应或错误文本。
    pub fn write(&self, level: &str, stage: &str, message: fmt::Arguments<'_>) {
        let Some(file) = &self.file else { return };
        let Ok(path) = file.lock() else { return };
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let line = format!(
            "{}.{:03} {level} [{stage}] {message}\n",
            time.as_secs(),
            time.subsec_millis()
        );
        let _ = io::stderr().write_all(line.as_bytes());
        if append(&path, line.as_bytes(), MAX_BYTES).is_err() {
            let _ = writeln!(
                io::stderr(),
                "WARN [log.file] 写入失败，日志仍输出到开发终端"
            );
        }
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
