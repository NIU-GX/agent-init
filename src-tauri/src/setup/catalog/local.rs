use super::{Bundle, MAX_RESPONSE, Manifest, Platform, ResolvedSkill, valid_id};
use crate::setup::{Diagnostics, Result};
use std::{fs, path::Path};

fn read_file(folder: &Path, name: &str) -> Result<String> {
    let path = folder.join(name);
    let metadata = fs::symlink_metadata(&path).map_err(|_| "localRead")?;
    if !metadata.is_file() || metadata.len() > MAX_RESPONSE as u64 {
        return Err("invalidLocalFile");
    }
    fs::read_to_string(path).map_err(|_| "localRead")
}

fn load(root: &Path, platform: &str, log: &Diagnostics) -> Result<(Manifest, Bundle)> {
    if !valid_id(platform) {
        return Err("protocol");
    }
    let folder = root.join(format!("setup-{platform}"));
    if !fs::symlink_metadata(&folder).is_ok_and(|meta| meta.is_dir()) {
        return Err("invalidLocalDirectory");
    }
    let read = |name| {
        read_file(&folder, name).inspect_err(|code| {
            log.write(
                "WARN",
                "skill.local",
                format_args!("{platform}/{name} 读取失败：{code}"),
            );
        })
    };
    let manifest = serde_json::from_str(&read("manifest.json")?).map_err(|_| "invalidManifest")?;
    let bundle = Bundle {
        manifest,
        instructions: read("SKILL.md")?,
    };
    let manifest = bundle.validate(platform)?;
    let mut lines = bundle.instructions.lines();
    let name_field = format!("name: {}", manifest.name);
    if lines.next() != Some("---") {
        return Err("invalidSkill");
    }
    let mut matches_name = false;
    loop {
        match lines.next() {
            Some("---") => break,
            Some(line) => matches_name |= line == name_field,
            None => return Err("invalidSkill"),
        }
    }
    if !matches_name || !lines.any(|line| !line.trim().is_empty()) {
        return Err("invalidSkill");
    }
    if manifest.display_name.trim().is_empty() || manifest.display_name.len() > 128 {
        return Err("invalidManifest");
    }
    Ok((manifest, bundle))
}

pub(in crate::setup) fn platforms(root: &Path, log: &Diagnostics) -> Result<Vec<Platform>> {
    let mut platforms = Vec::new();
    for entry in fs::read_dir(root).map_err(|_| "localRead")? {
        let entry = entry.map_err(|_| "localRead")?;
        let name = entry.file_name();
        let Some(id) = name.to_str().and_then(|name| name.strip_prefix("setup-")) else {
            continue;
        };
        let (manifest, _) = load(root, id, log).inspect_err(|code| {
            if valid_id(id) {
                log.write(
                    "WARN",
                    "skill.local",
                    format_args!("本地 Skill {id} 无效：{code}"),
                );
            }
        })?;
        let name = manifest.display_name.clone();
        let available = match manifest.target() {
            Ok(_) => true,
            Err("unavailable") => false,
            Err(code) => return Err(code),
        };
        log.write(
            "INFO",
            "catalog.local",
            format_args!("已读取 {id}，当前设备有安装目标={available}"),
        );
        platforms.push(Platform {
            id: id.to_owned(),
            name,
            available,
        });
    }
    if platforms.is_empty() {
        return Err("emptyLocalCatalog");
    }
    platforms.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(platforms)
}

pub(in crate::setup) fn target(
    root: &Path,
    platform: &str,
    log: &Diagnostics,
) -> Result<ResolvedSkill> {
    let (manifest, bundle) = load(root, platform, log)?;
    let target = manifest.target()?;
    log.write(
        "INFO",
        "skill.local",
        format_args!("已读取 {platform} 本地安装目标"),
    );
    Ok(ResolvedSkill { target, bundle })
}
