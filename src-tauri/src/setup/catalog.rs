use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub(super) mod local;
mod published;
mod remote;
pub(super) use remote::{endpoint, read_skill, select as select_remote};

pub const MAX_RESPONSE: usize = 1024 * 1024;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Bundle {
    pub manifest: serde_json::Value,
    pub instructions: String,
}

pub struct ResolvedSkill {
    pub target: Target,
    pub(super) bundle: Bundle,
}

pub(super) struct Client {
    pub id: &'static str,
    pub tool: &'static str,
    product: &'static str,
    kind: &'static str,
    family: &'static str,
}

impl Client {
    pub(super) fn compatible(&self, group: &super::models::ModelFamily) -> bool {
        group
            .tools
            .iter()
            .any(|tool| self.tool.eq_ignore_ascii_case(tool))
    }
}

// 同一家族的本地 Skill 按此顺序尝试。远程清单按发布者的目标顺序匹配。
pub(super) const CLIENTS: &[Client] = &[
    Client {
        id: "codex",
        tool: "Codex",
        product: "codex-desktop",
        kind: "desktop",
        family: "gpt",
    },
    Client {
        id: "claude",
        tool: "Claude Code",
        product: "claude-code",
        kind: "cli",
        family: "claude",
    },
    Client {
        id: "antigravity",
        tool: "Antigravity CLI",
        product: "antigravity-cli",
        kind: "cli",
        family: "gemini",
    },
    Client {
        id: "gemini",
        tool: "Gemini CLI",
        product: "gemini-cli",
        kind: "cli",
        family: "gemini",
    },
];

#[derive(Clone, Serialize, Deserialize)]
pub struct Target {
    os: String,
    arch: String,
    #[serde(default, rename = "models")]
    pub legacy_models: Vec<String>,
    pub product: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub adapter: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub lifecycle: Option<Lifecycle>,
    pub artifact: Option<Artifact>,
    #[serde(default)]
    pub runtimes: Vec<Runtime>,
    pub connection: Connection,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Lifecycle {
    pub minimum: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maximum: Option<String>,
    pub channels: Vec<String>,
    #[serde(default)]
    pub desktop: Option<DesktopIdentity>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DesktopIdentity {
    pub package: String,
    pub publisher: String,
    pub application: String,
    pub executable: String,
    #[serde(default)]
    pub config_directory: Option<String>,
}

impl Target {
    fn supports_installation(&self) -> bool {
        let protocol = match self.product.as_str() {
            "codex-desktop" | "codex" => "responses",
            "claude-code" => "messages",
            "gemini-cli" | "antigravity-cli" => "gemini",
            _ => return false,
        };
        if self.connection.protocol != protocol {
            return false;
        }
        if self.kind == "desktop"
            && self
                .lifecycle
                .as_ref()
                .and_then(|p| p.desktop.as_ref())
                .is_none()
        {
            return false;
        }
        if self.product == "antigravity-cli"
            && !matches!(
                self.artifact.as_ref().and_then(|a| a.install.as_ref()),
                Some(InstallFile::CopyExecutable | InstallFile::ExtractExecutable { .. })
            )
        {
            return false;
        }
        self.artifact
            .iter()
            .chain(self.runtimes.iter().map(|r| &r.artifact))
            .all(Artifact::usable)
    }

    pub fn bounds(&self) -> Result<(semver::Version, Option<semver::Version>), &'static str> {
        let parse = |s: &str| semver::Version::parse(s).map_err(|_| "invalidManifest");
        let target = parse(&self.version)?;
        let open_ended = self.kind == "cli"
            && matches!(self.product.as_str(), "claude-code" | "antigravity-cli");
        let Some(policy) = &self.lifecycle else {
            return Ok((target.clone(), (!open_ended).then_some(target)));
        };
        let min = parse(&policy.minimum)?;
        let max = policy.maximum.as_deref().map(parse).transpose()?;
        if !open_ended && max.is_none() {
            return Err("invalidManifest");
        }
        let mut channels = HashSet::new();
        let desktop = self.kind == "desktop";
        if target < min
            || max.as_ref().is_some_and(|upper| &target > upper)
            || policy.channels.is_empty()
            || desktop && policy.channels.len() != 1
            || desktop != policy.desktop.is_some()
            || policy.channels.iter().any(|c| {
                !channels.insert(c)
                    || !match c.as_str() {
                        "npm" | "managed" => !desktop,
                        "native" => {
                            !desktop
                                && matches!(
                                    self.product.as_str(),
                                    "claude-code" | "antigravity-cli"
                                )
                        }
                        "winget" | "msstore" => desktop && self.os == "windows",
                        "homebrew" => desktop && self.os == "macos",
                        "flatpak" => desktop && self.os == "linux",
                        _ => false,
                    }
            })
        {
            return Err("invalidManifest");
        }
        if let Some(id) = &policy.desktop {
            for s in [&id.package, &id.application, &id.executable] {
                if s.is_empty()
                    || s.len() > 160
                    || !s.as_bytes()[0].is_ascii_alphanumeric()
                    || !s
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._- ".contains(&b))
                    || s.contains("..")
                {
                    return Err("invalidManifest");
                }
            }
            if id
                .config_directory
                .as_ref()
                .is_some_and(|dir| !dir.strip_prefix('.').is_some_and(valid_id))
            {
                return Err("invalidManifest");
            }
            if id.publisher.trim().is_empty()
                || id.publisher.len() > 512
                || id.publisher.chars().any(char::is_control)
            {
                return Err("invalidManifest");
            }
        }
        Ok((min, if open_ended { None } else { max }))
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Artifact {
    pub urls: Vec<String>,
    pub redirect_origins: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sha256: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sha512: String,
    pub install: Option<InstallFile>,
}

impl Artifact {
    fn usable(&self) -> bool {
        let https = |url: &String| {
            reqwest::Url::parse(url).is_ok_and(|u| {
                u.scheme() == "https"
                    && u.has_host()
                    && u.username().is_empty()
                    && u.password().is_none()
            })
        };
        let (hash, length) = match (self.sha256.is_empty(), self.sha512.is_empty()) {
            (false, true) => (&self.sha256, 64),
            (true, false) => (&self.sha512, 128),
            _ => return false,
        };
        !self.urls.is_empty()
            && self.urls.iter().all(https)
            && hash.len() == length
            && hash
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            && match self.install.as_ref() {
                None => false,
                Some(InstallFile::ExtractExecutable { member }) => {
                    !member.starts_with('-')
                        && member
                            .split(['/', '\\'])
                            .all(|p| !p.is_empty() && p != "." && p != ".." && !p.contains(':'))
                }
                Some(_) => true,
            }
    }
}

#[derive(Clone, serde::Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "camelCase", deny_unknown_fields)]
pub enum InstallFile {
    CopyExecutable,
    ExtractExecutable { member: String },
    ExtractPackage,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Runtime {
    pub id: String,
    pub version: String,
    pub artifact: Artifact,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fallback_protocols: Vec<String>,
    pub base_url: String,
    pub protocol: String,
}

fn system_matches(os: &str, arch: &str) -> bool {
    os == std::env::consts::OS
        && matches!(
            (std::env::consts::ARCH, arch),
            ("x86_64", "x64") | ("aarch64", "arm64")
        )
}

pub fn valid_id(value: &str) -> bool {
    value.len() <= 64
        && value.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && value.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
}

fn host_target(target: &serde_json::Value) -> bool {
    system_matches(
        target["os"].as_str().unwrap_or(""),
        target["arch"].as_str().unwrap_or(""),
    )
}

fn matches_client(target: &serde_json::Value, product: &str, kind: &str) -> bool {
    target["kind"] == kind
        && (target["product"] == product
            || product == "codex-desktop" && kind == "desktop" && target["product"] == "codex")
}

impl Bundle {
    fn targets(&self) -> super::Result<&[serde_json::Value]> {
        if self.instructions.trim().is_empty() {
            return Err("invalidSkill");
        }
        let targets = self
            .manifest
            .get("targets")
            .and_then(|v| v.as_array())
            .ok_or("invalidManifest")?;
        if !targets.is_empty()
            && !targets.iter().any(|t| {
                ["os", "arch", "product", "kind"]
                    .iter()
                    .all(|&field| t[field].as_str().is_some_and(|s| !s.is_empty()))
            })
        {
            return Err("invalidManifest");
        }
        Ok(targets)
    }

    pub(super) fn match_target(
        &self,
        platform: &str,
        product: &str,
        kind: &str,
    ) -> super::Result<(&serde_json::Value, Target)> {
        if !valid_id(platform) {
            return Err("invalidSkill");
        }
        let mut matches = self
            .targets()?
            .iter()
            .filter(|t| host_target(t) && matches_client(t, product, kind));
        let value = matches.next().ok_or("unavailable")?;
        if matches.next().is_some() {
            return Err("invalidManifest");
        }
        let mut target = Target::deserialize(value).map_err(|_| "invalidManifest")?;
        target.product = product.to_owned();
        if !super::pi::trusted_gateway(&target.connection.base_url) {
            return Err("piGateway");
        }
        target.bounds()?;
        if !target.supports_installation() {
            return Err("invalidManifest");
        }
        Ok((value, target))
    }

    pub(super) fn resolve(
        mut self,
        platform: &str,
        product: &str,
        kind: &str,
    ) -> super::Result<ResolvedSkill> {
        let (record, mut target) = self.match_target(platform, product, kind)?;
        let mut selected = record.clone();
        selected["product"] = serde_json::json!(target.product);
        // Pi 用 name 建立任务目录。目录名和凭据条目都绑定宿主已识别的工具。
        if target.kind == "cli"
            && matches!(target.product.as_str(), "claude-code" | "antigravity-cli")
        {
            // 老网关发布的步骤会等待已移除的 helperCommand。制品仍取本次发布记录。
            if target.product == "claude-code"
                && self.instructions.contains("apiKeyHelper")
                && self.instructions.contains("helperCommand")
            {
                let mut lines: Vec<_> = self
                    .instructions
                    .lines()
                    .filter(|line| {
                        !line.contains("apiKeyHelper") && !line.contains("helperCommand")
                    })
                    .collect();
                lines.push("调用 connection_files 获取含 ANTHROPIC_AUTH_TOKEN 占位符的 settings.json 草稿，用 verify_client 提交入口和实际版本并验证连接。");
                self.instructions = lines.join("\n");
            }
            if let Some(policy) = target.lifecycle.as_mut() {
                policy.maximum = None;
            }
            if let Some(policy) = selected["lifecycle"].as_object_mut() {
                policy.remove("maximum");
            }
        }
        self.manifest["targets"] = serde_json::json!([selected]);
        self.manifest["name"] = serde_json::json!(format!("setup-{platform}"));
        self.manifest["platform"] = serde_json::json!(platform);
        Ok(ResolvedSkill {
            target,
            bundle: self,
        })
    }
}
