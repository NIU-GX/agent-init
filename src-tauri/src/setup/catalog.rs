use base64::{Engine, engine::general_purpose::STANDARD};
use ring::signature::{ED25519, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

#[cfg(all(dev, debug_assertions))]
pub(super) mod local;

pub const MAX_RESPONSE: usize = 1024 * 1024;

#[derive(Deserialize)]
struct Envelope {
    payload: String,
    signature: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Index {
    schema_version: u32,
    min_host_version: String,
    pub revision: u64,
    pub skills: Vec<Skill>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Skill {
    name: String,
    pub platform: String,
    display_name: String,
    version: String,
    pub sha256: String,
    pub path: String,
    targets: Vec<System>,
}

#[derive(Deserialize)]
struct System {
    os: String,
    arch: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Bundle {
    pub manifest: serde_json::Value,
    pub instructions: String,
}

pub struct ResolvedSkill {
    pub target: Target,
    pub(super) bundle: Bundle,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    schema_version: u32,
    name: String,
    platform: String,
    #[cfg(all(dev, debug_assertions))]
    #[serde(default)]
    display_name: String,
    version: String,
    steps: Vec<String>,
    targets: Vec<Target>,
}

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
    pub maximum: String,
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
    pub fn bounds(&self) -> Result<(semver::Version, semver::Version), &'static str> {
        let parse = |s: &str| semver::Version::parse(s).map_err(|_| "invalidManifest");
        let target = parse(&self.version)?;
        let Some(policy) = &self.lifecycle else {
            return Ok((target.clone(), target));
        };
        let min = parse(&policy.minimum)?;
        let max = parse(&policy.maximum)?;
        let mut channels = HashSet::new();
        let desktop = self.kind == "desktop";
        if target < min
            || target > max
            || policy.channels.is_empty()
            || desktop && policy.channels.len() != 1
            || desktop != policy.desktop.is_some()
            || policy.channels.iter().any(|c| {
                !channels.insert(c)
                    || !match c.as_str() {
                        "npm" | "managed" => !desktop,
                        "native" => !desktop && self.product == "claude-code",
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
        Ok((min, max))
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Artifact {
    pub urls: Vec<String>,
    pub redirect_origins: Vec<String>,
    pub sha256: String,
    pub install: Option<InstallFile>,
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

#[derive(Serialize)]
pub struct Platform {
    pub id: String,
    pub name: String,
    pub available: bool,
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

impl Skill {
    pub fn platform(&self) -> Platform {
        Platform {
            id: self.platform.clone(),
            name: self.display_name.clone(),
            available: self
                .targets
                .iter()
                .any(|target| system_matches(&target.os, &target.arch)),
        }
    }

    pub fn resolve(&self, bytes: &[u8]) -> Result<ResolvedSkill, &'static str> {
        if format!("{:x}", Sha256::digest(bytes)) != self.sha256 {
            return Err("digestMismatch");
        }
        let bundle: Bundle = serde_json::from_slice(bytes).map_err(|_| "protocol")?;
        let manifest = bundle.validate(&self.platform)?;
        if manifest.version != self.version {
            return Err("protocol");
        }
        Ok(ResolvedSkill {
            target: manifest.target()?,
            bundle,
        })
    }
}

impl Bundle {
    fn validate(&self, platform: &str) -> Result<Manifest, &'static str> {
        let manifest = Manifest::deserialize(&self.manifest).map_err(|_| "invalidManifest")?;
        if !matches!(manifest.schema_version, 1 | 2)
            || !valid_id(platform)
            || manifest.platform != platform
            || manifest.name != format!("setup-{platform}")
            || semver::Version::parse(&manifest.version).is_err()
            || manifest.steps != ["detect", "download", "install", "configure", "verify"]
            || self.instructions.trim().is_empty()
        {
            return Err("protocol");
        }
        Ok(manifest)
    }
}

impl Manifest {
    fn target(self) -> Result<Target, &'static str> {
        let mut matches = self
            .targets
            .into_iter()
            .filter(|t| system_matches(&t.os, &t.arch));
        let target = matches.next().ok_or("unavailable")?;
        if matches.next().is_some() || !valid_id(&target.connection.protocol) {
            return Err("protocol");
        }
        if target.lifecycle.is_some() {
            target.bounds()?;
        }
        Ok(target)
    }
}

pub fn public_key(pem: &str) -> Option<Vec<u8>> {
    let pem = pem
        .trim()
        .strip_prefix("-----BEGIN PUBLIC KEY-----")?
        .strip_suffix("-----END PUBLIC KEY-----")?;
    let der = STANDARD
        .decode(pem.split_whitespace().collect::<String>())
        .ok()?;
    der.strip_prefix(&[
        0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
    ])
    .filter(|key| key.len() == 32)
    .map(<[u8]>::to_vec)
}

pub fn parse_index(bytes: &[u8], public_key: &[u8]) -> Result<Index, &'static str> {
    let envelope: Envelope = serde_json::from_slice(bytes).map_err(|_| "protocol")?;
    let payload = STANDARD.decode(envelope.payload).map_err(|_| "protocol")?;
    let signature = STANDARD
        .decode(envelope.signature)
        .map_err(|_| "signatureInvalid")?;
    UnparsedPublicKey::new(&ED25519, public_key)
        .verify(&payload, &signature)
        .map_err(|_| "signatureInvalid")?;
    let index: Index = serde_json::from_slice(&payload).map_err(|_| "protocol")?;
    let host = semver::Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo package version");
    let version = semver::Version::parse(&index.min_host_version).map_err(|_| "protocol")?;
    let mut seen = HashSet::new();
    if index.schema_version != 1 || host < version {
        return Err("incompatibleIndex");
    }
    if index.revision == 0
        || index.skills.iter().any(|skill| {
            !valid_id(&skill.platform)
                || !seen.insert(&skill.platform)
                || skill.name != format!("setup-{}", skill.platform)
                || skill.display_name.trim().is_empty()
                || skill.display_name.len() > 128
                || semver::Version::parse(&skill.version).is_err()
                || skill.sha256.len() != 64
                || !skill.sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
                || skill.path != format!("packages/{}.json", skill.sha256)
        })
    {
        return Err("protocol");
    }
    Ok(index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::{
        rand::SystemRandom,
        signature::{Ed25519KeyPair, KeyPair},
    };
    use serde_json::json;

    #[test]
    fn accepts_publisher_index_and_rejects_tampering_or_incompatible_host() {
        let key = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        let pair = Ed25519KeyPair::from_pkcs8(key.as_ref()).unwrap();
        let build = |host: &str, collision: bool| {
            let sha = "1".repeat(64);
            let skill = json!({
                "name": "setup-codex", "platform": "codex", "displayName": "Codex",
                "version": "1.0.0", "sha256": sha, "path": format!("packages/{sha}.json"),
                "targets": [],
            });
            let skills = if collision {
                vec![skill.clone(), skill]
            } else {
                vec![skill]
            };
            let payload = serde_json::to_vec(&json!({
                "schemaVersion": 1, "revision": 1, "minHostVersion": host, "skills": skills,
            }))
            .unwrap();
            json!({"payload": STANDARD.encode(&payload), "signature": STANDARD.encode(pair.sign(&payload).as_ref())})
        };
        let decode = |value| {
            parse_index(
                &serde_json::to_vec(&value).unwrap(),
                pair.public_key().as_ref(),
            )
        };
        assert_eq!(
            decode(build("0.1.0", false)).unwrap().skills[0].platform,
            "codex"
        );
        assert!(decode(build("999.0.0", false)).is_err());
        assert!(decode(build("0.1.0", true)).is_err());
        let mut altered = build("0.1.0", false);
        altered["signature"] = json!(STANDARD.encode([0; 64]));
        assert!(decode(altered).is_err());
    }
}
