use super::{Result, catalog::Artifact};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Component, Path},
};

pub const MAX_BINARY: u64 = 1024 * 1024 * 1024;

// 所有写入/删除都局限于应用拥有的根目录；拒绝子目录中的符号链接和路径逃逸。
pub fn ensure_owned(root: &Path, path: &Path) -> Result<()> {
    let relative = path
        .strip_prefix(root)
        .map_err(|_| "工具目录超出应用管理范围")?;
    if relative
        .components()
        .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err("工具目录路径无效".into());
    }
    let mut current = root.to_path_buf();
    for component in std::iter::once(None).chain(relative.components().map(Some)) {
        if let Some(component) = component {
            current.push(component);
        }
        match fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err("工具目录包含符号链接，请手动检查".into());
            }
            Ok(_) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(_) => return Err("无法检查工具目录权限".into()),
        }
    }
    Ok(())
}

pub fn remove_owned(root: &Path, path: &Path) -> Result<()> {
    ensure_owned(root, path)?;
    if path == root {
        return Err("不允许删除工具根目录".into());
    }
    if path.is_dir() {
        fs::remove_dir_all(path).map_err(|_| "未完成安装目录清理失败，请重试".to_string())
    } else if path.exists() {
        fs::remove_file(path).map_err(|_| "未完成下载清理失败，请重试".to_string())
    } else {
        Ok(())
    }
}

pub fn checksum(path: &Path) -> Result<String> {
    let mut file = File::open(path).map_err(|_| "无法读取下载制品")?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let size = file.read(&mut buffer).map_err(|_| "读取制品失败")?;
        if size == 0 {
            break;
        }
        hasher.update(&buffer[..size]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

pub fn verify(path: &Path, artifact: &Artifact) -> Result<()> {
    if fs::metadata(path).map_err(|_| "无法读取制品大小")?.len() != artifact.size
        || checksum(path)? != artifact.checksum
    {
        return Err("制品 SHA-256 校验失败，需要重新下载".into());
    }
    Ok(())
}

pub fn extract(path: &Path, artifact: &Artifact, output: &Path) -> Result<()> {
    if artifact.archive {
        let decoder =
            flate2::read::GzDecoder::new(File::open(path).map_err(|_| "无法打开已验证制品")?);
        let mut archive = tar::Archive::new(decoder);
        let mut found = false;
        for entry in archive.entries().map_err(|_| "安装包归档格式无效")? {
            let mut entry = entry.map_err(|_| "无法读取安装包归档")?;
            let entry_path = entry.path().map_err(|_| "安装包路径无效")?.into_owned();
            if entry_path
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
                || !entry.header().entry_type().is_file()
            {
                return Err("安装包包含不安全路径或文件类型".into());
            }
            // 不将归档内容直接解包到文件系统，仅提取明确的单一二进制文件。
            if entry_path != Path::new(&artifact.member) {
                return Err("安装包包含未知文件".into());
            }
            if found || entry.size() > MAX_BINARY {
                return Err("安装包大小或文件数量异常".into());
            }
            let mut file = File::create(output).map_err(|_| "无法写入隔离安装目录")?;
            std::io::copy(&mut entry, &mut file).map_err(|_| "解包失败")?;
            file.sync_all().map_err(|_| "保存工具文件失败")?;
            found = true;
        }
        if !found {
            return Err("安装包缺少工具可执行文件".into());
        }
    } else {
        if artifact.size > MAX_BINARY {
            return Err("制品超出大小限制".into());
        }
        fs::copy(path, output).map_err(|_| "无法写入隔离安装目录")?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(output, fs::Permissions::from_mode(0o755))
            .map_err(|_| "无法设置工具执行权限")?;
    }
    Ok(())
}

pub fn complete(stage: &Path) -> Result<()> {
    let mut file = File::create(stage.join(".complete")).map_err(|_| "无法保存安装完成记录")?;
    file.write_all(b"verified-v1")
        .map_err(|_| "无法保存安装完成记录")?;
    file.sync_all().map_err(|_| "保存安装记录失败".to_string())
}
