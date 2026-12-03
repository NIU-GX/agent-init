use super::{Result, ToolId};
use serde_json::Value;

pub const CLAUDE_ROOT: &str = "https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases";
pub const CODEX_RELEASE: &str = "https://api.github.com/repos/openai/codex/releases/latest";

#[derive(Clone, Debug)]
pub struct Artifact {
    pub version: String,
    pub url: String,
    pub checksum: String,
    pub size: u64,
    pub member: String,
    pub archive: bool,
}

pub fn version(value: &str) -> Result<semver::Version> {
    let parsed =
        semver::Version::parse(value).map_err(|_| "官方版本信息格式不受支持".to_string())?;
    if !parsed.pre.is_empty() || !parsed.build.is_empty() {
        return Err("暂不安装预发布或未知格式版本".into());
    }
    Ok(parsed)
}

pub fn compatible(tool: ToolId, value: &str) -> bool {
    let Ok(v) = version(value) else { return false };
    match tool {
        ToolId::Claude => v.major == 2,
        ToolId::Codex => (v.major == 0 && v.minor >= 100) || v.major == 1,
    }
}

pub fn platform(tool: ToolId, os: &str, arch: &str) -> Result<String> {
    let cpu = match arch {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => return Err("暂不支持当前处理器架构".into()),
    };
    match tool {
        ToolId::Claude => Ok(format!(
            "{}-{cpu}",
            match os {
                "windows" => "win32",
                "macos" => "darwin",
                "linux" => "linux",
                _ => return Err("暂不支持当前操作系统".into()),
            }
        )),
        ToolId::Codex => Ok(format!(
            "{arch}-{}",
            match os {
                "windows" => "pc-windows-msvc",
                "macos" => "apple-darwin",
                "linux" => "unknown-linux-musl",
                _ => return Err("暂不支持当前操作系统".into()),
            }
        )),
    }
}

fn digest(value: Option<&str>) -> Result<String> {
    let value = value.ok_or("官方来源缺少 SHA-256 完整性信息")?;
    if value.len() != 64 || !value.bytes().all(|v| v.is_ascii_hexdigit()) {
        return Err("官方完整性信息格式不受支持".into());
    }
    Ok(value.to_ascii_lowercase())
}

pub fn claude_artifact(release: &str, manifest: &Value, target: &str) -> Result<Artifact> {
    version(release)?;
    if manifest["version"].as_str() != Some(release) || !compatible(ToolId::Claude, release) {
        return Err("Claude 官方版本与清单不一致或不兼容".into());
    }
    let data = &manifest["platforms"][target];
    let member = if target.starts_with("win32-") {
        "claude.exe"
    } else {
        "claude"
    };
    if data["binary"].as_str() != Some(member) {
        return Err("官方清单不包含此平台制品".into());
    }
    Ok(Artifact {
        version: release.into(),
        url: format!("{CLAUDE_ROOT}/{release}/{target}/{member}"),
        checksum: digest(data["checksum"].as_str())?,
        size: data["size"]
            .as_u64()
            .filter(|s| *s > 0)
            .ok_or("官方制品大小无效")?,
        member: member.into(),
        archive: false,
    })
}

pub fn codex_artifact(release: &Value, target: &str) -> Result<Artifact> {
    let tag = release["tag_name"].as_str().ok_or("官方发布信息缺少版本")?;
    let value = tag.strip_prefix("rust-v").ok_or("未知 Codex 发布格式")?;
    version(value)?;
    if !compatible(ToolId::Codex, value) {
        return Err("官方 Codex 版本尚不兼容".into());
    }
    let member = format!(
        "codex-{target}{}",
        if target.contains("windows") {
            ".exe"
        } else {
            ""
        }
    );
    let name = format!("{member}.tar.gz");
    let data = release["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|a| a["name"].as_str() == Some(&name)))
        .ok_or("官方发布不包含此平台制品")?;
    let url = format!("https://github.com/openai/codex/releases/download/{tag}/{name}");
    if data["browser_download_url"].as_str() != Some(&url) {
        return Err("官方制品地址不匹配".into());
    }
    Ok(Artifact {
        version: value.into(),
        url,
        checksum: digest(
            data["digest"]
                .as_str()
                .and_then(|d| d.strip_prefix("sha256:")),
        )?,
        size: data["size"]
            .as_u64()
            .filter(|s| *s > 0)
            .ok_or("官方制品大小无效")?,
        member,
        archive: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn official_fixtures_map_platforms_and_reject_unknown_metadata() {
        let claude: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/tools/claude-manifest.json"
        ))
        .unwrap();
        let codex: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/tools/codex-release.json"
        ))
        .unwrap();
        for os in ["windows", "macos", "linux"] {
            for arch in ["x86_64", "aarch64"] {
                let a = claude_artifact(
                    "2.1.334",
                    &claude,
                    &platform(ToolId::Claude, os, arch).unwrap(),
                )
                .unwrap();
                assert!(a.url.starts_with(CLAUDE_ROOT));
                let b =
                    codex_artifact(&codex, &platform(ToolId::Codex, os, arch).unwrap()).unwrap();
                assert!(b.archive);
            }
        }
        assert!(platform(ToolId::Claude, "freebsd", "x86_64").is_err());
        assert!(platform(ToolId::Codex, "linux", "riscv64").is_err());
        assert!(claude_artifact("../evil", &claude, "win32-x64").is_err());
        assert!(claude_artifact("2.0.0", &claude, "win32-x64").is_err());
        let mut invalid = codex.clone();
        invalid["assets"][0]["digest"] = Value::Null;
        let name = codex["assets"][0]["name"].as_str().unwrap();
        let target = name
            .strip_prefix("codex-")
            .unwrap()
            .strip_suffix(".tar.gz")
            .unwrap()
            .trim_end_matches(".exe");
        assert!(codex_artifact(&invalid, target).is_err());
        invalid["assets"][0]["digest"] = codex["assets"][0]["digest"].clone();
        invalid["assets"][0]["browser_download_url"] = "https://example.com/evil".into();
        assert!(codex_artifact(&invalid, target).is_err());
    }
}
