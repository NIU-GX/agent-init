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

pub fn digest(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    let mut input = fs::File::open(path).map_err(|_| "artifactRead")?;
    io::copy(&mut input, &mut hash).map_err(|_| "artifactRead")?;
    Ok(format!("{:x}", hash.finalize()))
}

pub async fn fetch(artifact: &Artifact, cache: &Path, log: &Diagnostics) -> Result<PathBuf> {
    if artifact.sha256.len() != 64
        || !artifact.sha256.bytes().all(|b| b.is_ascii_hexdigit())
        || artifact.urls.is_empty()
    {
        return Err("invalidManifest");
    }
    fs::create_dir_all(cache).map_err(|_| "artifactWrite")?;
    let destination = cache.join(&artifact.sha256);
    if destination.is_file() && digest(&destination)? == artifact.sha256 {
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
            let result = async {
                let mut response = client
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
                let mut file =
                    tempfile::NamedTempFile::new_in(cache).map_err(|_| "artifactWrite")?;
                let mut size = 0;
                let mut hash = Sha256::new();
                while let Some(chunk) = response.chunk().await.map_err(|_| "network")? {
                    size += chunk.len() as u64;
                    if size > LIMIT {
                        return Err("artifactSize");
                    }
                    hash.update(&chunk);
                    file.write_all(&chunk).map_err(|_| "artifactWrite")?;
                }
                if format!("{:x}", hash.finalize()) != artifact.sha256 {
                    return Err("digestMismatch");
                }
                file.persist(&destination).map_err(|_| "artifactWrite")?;
                Ok(())
            }
            .await;
            match result {
                Ok(()) => return Ok(destination),
                Err(code) => {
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
