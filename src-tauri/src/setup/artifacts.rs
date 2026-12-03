use super::{Diagnostics, Result, catalog::Artifact};
use reqwest::Url;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    time::Duration,
};

const LIMIT: u64 = 1024 * 1024 * 1024;

fn https(value: &str) -> Result<Url> {
    let url = Url::parse(value).map_err(|_| "artifactUrl")?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err("artifactUrl");
    }
    Ok(url)
}

pub async fn digest(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    use tokio::io::AsyncReadExt;
    let mut input = tokio::fs::File::open(path)
        .await
        .map_err(|_| "artifactRead")?;
    let mut buffer = vec![0; 256 * 1024];
    loop {
        let n = input.read(&mut buffer).await.map_err(|_| "artifactRead")?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

pub type Progress<'a> = dyn Fn(u64, Option<u64>) + Send + Sync + 'a;

pub fn write_error(error: io::Error) -> &'static str {
    if error.kind() == io::ErrorKind::StorageFull {
        "diskFull"
    } else {
        "artifactWrite"
    }
}

#[cfg(windows)]
fn available_space(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let path: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut available = 0;
    // path 已以 NUL 结尾，available 在调用期间有效，其余两个输出为可选。
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(available)
}

#[cfg(unix)]
fn available_space(path: &Path) -> Option<u64> {
    let stat = rustix::fs::statvfs(path).ok()?;
    Some(stat.f_bavail.saturating_mul(stat.f_frsize))
}

fn check_capacity(total: Option<u64>, available: Option<u64>) -> Result<()> {
    if total.is_some_and(|n| n > LIMIT) {
        return Err("artifactSize");
    }
    if total.zip(available).is_some_and(|(n, free)| n > free) {
        return Err("diskFull");
    }
    Ok(())
}

async fn receive(
    mut response: reqwest::Response,
    destination: &Path,
    sha256: &str,
    progress: &Progress<'_>,
) -> Result<()> {
    let cache = destination.parent().ok_or("artifactWrite")?;
    let total = response.content_length();
    progress(0, total);
    check_capacity(total, available_space(cache))?;
    let mut file = tempfile::NamedTempFile::new_in(cache).map_err(write_error)?;
    let mut size = 0;
    let mut hash = Sha256::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "network")? {
        size += chunk.len() as u64;
        if size > LIMIT {
            return Err("artifactSize");
        }
        file.write_all(&chunk).map_err(write_error)?;
        hash.update(&chunk);
        progress(size, total);
    }
    if format!("{:x}", hash.finalize()) != sha256 {
        return Err("digestMismatch");
    }
    file.persist(destination)
        .map_err(|e| write_error(e.error))?;
    Ok(())
}

pub async fn fetch(
    artifact: &Artifact,
    cache: &Path,
    log: &Diagnostics,
    progress: &Progress<'_>,
) -> Result<PathBuf> {
    if artifact.sha256.len() != 64
        || !artifact.sha256.bytes().all(|b| b.is_ascii_hexdigit())
        || artifact.urls.is_empty()
    {
        return Err("invalidManifest");
    }
    fs::create_dir_all(cache).map_err(write_error)?;
    let destination = cache.join(&artifact.sha256);
    if destination.is_file() && digest(&destination).await? == artifact.sha256 {
        log.write(
            "INFO",
            "skill.download",
            format_args!("已复用通过 SHA-256 校验的缓存制品"),
        );
        return Ok(destination);
    }
    let urls = artifact
        .urls
        .iter()
        .map(|s| https(s))
        .collect::<Result<Vec<_>>>()?;
    let mut origins = urls.iter().map(|u| u.origin()).collect::<Vec<_>>();
    for value in &artifact.redirect_origins {
        origins.push(https(value)?.origin());
    }
    let client = reqwest::Client::builder()
        .https_only(true)
        .user_agent("AgentInit-Setup")
        .connect_timeout(Duration::from_secs(12))
        .read_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(480))
        .redirect(reqwest::redirect::Policy::custom(move |r| {
            if r.previous().len() < 5
                && r.url().username().is_empty()
                && r.url().password().is_none()
                && origins.contains(&r.url().origin())
            {
                r.follow()
            } else {
                r.error("artifactRedirect")
            }
        }))
        .build()
        .map_err(|_| "network")?;
    let mut last = "network";
    for attempt in 1..=2 {
        for (index, url) in urls.iter().enumerate() {
            log.write(
                "INFO",
                "skill.download",
                format_args!("制品线路 #{}，尝试 {attempt}", index + 1),
            );
            progress(0, None);
            let result = async {
                let response = client
                    .get(url.clone())
                    .send()
                    .await
                    .map_err(|_| "network")?;
                log.write(
                    "INFO",
                    "skill.download",
                    format_args!(
                        "HTTP {}，制品大小={:?}",
                        response.status().as_u16(),
                        response.content_length()
                    ),
                );
                if !response.status().is_success() {
                    return Err("artifactHttp");
                }
                receive(response, &destination, &artifact.sha256, progress).await
            }
            .await;
            match result {
                Ok(()) => return Ok(destination),
                Err(code) => {
                    if matches!(code, "diskFull" | "artifactWrite") {
                        return Err(code);
                    }
                    last = code;
                    log.write(
                        "WARN",
                        "skill.download",
                        format_args!("线路 #{} 失败，原因={code}", index + 1),
                    );
                }
            }
        }
    }
    Err(last)
}

// 只写入新建暂存目录，拒绝绝对路径、父目录、链接和特殊文件。
pub fn unpack_package(archive: &Path, root: &Path) -> Result<()> {
    let reader = flate2::read::GzDecoder::new(fs::File::open(archive).map_err(|_| "artifactRead")?);
    let mut tar = tar::Archive::new(reader);
    let mut total = 0;
    for entry in tar.entries().map_err(|_| "archive")? {
        let mut entry = entry.map_err(|_| "archive")?;
        let path = entry.path().map_err(|_| "archive")?.into_owned();
        if path
            .components()
            .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
            || !path.starts_with("package")
        {
            return Err("archive");
        }
        let out = root.join(path);
        if entry.header().entry_type().is_dir() {
            fs::create_dir_all(out).map_err(|_| "artifactWrite")?;
            continue;
        }
        total += entry.size().min(LIMIT + 1);
        if !entry.header().entry_type().is_file() || total > LIMIT {
            return Err("archive");
        }
        fs::create_dir_all(out.parent().ok_or("archive")?).map_err(|_| "artifactWrite")?;
        let mut file = fs::File::create_new(out).map_err(|_| "artifactWrite")?;
        io::copy(&mut entry, &mut file).map_err(|_| "archive")?;
    }
    Ok(())
}

// 系统 tar 支持 Windows ZIP 和 Unix tar.xz。只读取固定成员；归档不控制目标路径。
pub async fn extract_member(archive: &Path, member: &str, out: &Path) -> Result<()> {
    let tar = if cfg!(windows) {
        PathBuf::from(std::env::var_os("SystemRoot").ok_or("archiveTool")?).join("System32/tar.exe")
    } else {
        PathBuf::from("/usr/bin/tar")
    };
    let output = fs::File::create_new(out).map_err(|_| "artifactWrite")?;
    let mut cmd = tokio::process::Command::new(tar);
    cmd.arg("-xOf")
        .arg(archive)
        .arg(member)
        .stdout(output)
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    let status = tokio::time::timeout(Duration::from_secs(120), cmd.status())
        .await
        .map_err(|_| "archive")?
        .map_err(|_| "archiveTool")?;
    let size = fs::metadata(out).map_err(|_| "archive")?.len();
    if !status.success() || size == 0 || size > LIMIT {
        return Err("archive");
    }
    Ok(())
}

pub fn executable(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))
            .map_err(|_| "artifactWrite")?;
    }
    let _ = path;
    Ok(())
}

// 检查整个安装（含 Gemini 的 JS 依赖），不能凭同名二进制复用安装。
pub fn tree_hash(root: &Path) -> Result<String> {
    fn visit(root: &Path, dir: &Path, hash: &mut Sha256) -> Result<()> {
        let mut paths = fs::read_dir(dir)
            .map_err(|_| "artifactRead")?
            .map(|e| e.map(|e| e.path()))
            .collect::<io::Result<Vec<_>>>()
            .map_err(|_| "artifactRead")?;
        paths.sort();
        for path in paths {
            let ty = fs::symlink_metadata(&path).map_err(|_| "artifactRead")?;
            if ty.is_dir() {
                visit(root, &path, hash)?;
            } else if ty.is_file() {
                let name = path
                    .strip_prefix(root)
                    .map_err(|_| "artifactRead")?
                    .to_str()
                    .ok_or("archive")?;
                hash.update(name.as_bytes());
                hash.update([0]);
                hash.update(ty.len().to_le_bytes());
                io::copy(
                    &mut fs::File::open(&path)
                        .map_err(|_| "artifactRead")?
                        .take(LIMIT + 1),
                    hash,
                )
                .map_err(|_| "artifactRead")?;
            } else {
                return Err("archive");
            }
        }
        Ok(())
    }
    let mut hash = Sha256::new();
    visit(root, root, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

#[cfg(test)]
mod transfer_tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn content_length_is_checked_against_available_space() {
        assert_eq!(
            check_capacity(Some(419112096), Some(176721920)),
            Err("diskFull")
        );
        assert_eq!(check_capacity(Some(64), Some(64)), Ok(()));
        assert_eq!(check_capacity(None, Some(0)), Ok(()));
        assert_eq!(write_error(io::ErrorKind::StorageFull.into()), "diskFull");
        let temp = tempfile::tempdir().unwrap();
        assert!(available_space(temp.path()).is_some());
    }

    #[tokio::test]
    async fn aborting_stalled_body_discards_partial_file_and_preserves_verified_cache() {
        let root = tempfile::tempdir().unwrap();
        let destination = root.path().join("new-artifact");
        let cached = root.path().join("verified");
        fs::write(&cached, b"verified").unwrap();
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0; 2048];
            socket.read(&mut request).await.unwrap();
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 64\r\n\r\npart")
                .await
                .unwrap();
            tokio::time::timeout(Duration::from_secs(5), socket.read(&mut request)).await
        });
        let response = reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .get(format!("http://{addr}"))
            .send()
            .await
            .unwrap();
        let (tx, mut updates) = tokio::sync::mpsc::unbounded_channel();
        let worker = tokio::spawn(async move {
            receive(response, &destination, "", &|size, total| {
                tx.send((size, total)).unwrap();
            })
            .await
        });
        assert_eq!(updates.recv().await, Some((0, Some(64))));
        assert_eq!(updates.recv().await, Some((4, Some(64))));
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 2);
        worker.abort();
        assert!(worker.await.unwrap_err().is_cancelled());
        let closed = server.await.unwrap().unwrap();
        assert!(matches!(closed, Ok(0) | Err(_)));
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
        assert_eq!(fs::read(cached).unwrap(), b"verified");
    }
}
