use super::{Bundle, CLIENTS, Client, ResolvedSkill, host_target, matches_client};
use crate::setup::{Diagnostics, Result, models::ModelFamily};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(in crate::setup) fn root(resources: &Path) -> PathBuf {
    #[cfg(all(dev, debug_assertions))]
    {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../skills");
        if repo.is_dir() {
            return repo;
        }
    }
    resources.join("skills")
}

pub(in crate::setup) fn target(
    root: &Path,
    platform: &str,
    product: &str,
    kind: &str,
) -> Result<ResolvedSkill> {
    let folder = root.join(match platform {
        "codex" => "setup-codex",
        "antigravity" => "setup-antigravity",
        "claude" => "setup-claude",
        "gemini" => "setup-gemini",
        _ => return Err("unknownTool"),
    });
    let bundle = Bundle {
        manifest: serde_json::from_slice(
            &fs::read(folder.join("manifest.json")).map_err(|_| "localSkillMissing")?,
        )
        .map_err(|_| "localSkillInvalid")?,
        instructions: fs::read_to_string(folder.join("SKILL.md"))
            .map_err(|_| "localSkillMissing")?,
    };
    bundle
        .resolve(platform, product, kind)
        .map_err(|code| match code {
            "unavailable" => "localSkillUnavailable",
            _ => "localSkillInvalid",
        })
}

fn local_client(
    root: &Path,
    group: &ModelFamily,
    log: &Diagnostics,
) -> Result<(&'static Client, ResolvedSkill)> {
    let mut clients: Vec<_> = CLIENTS.iter().filter(|c| c.compatible(group)).collect();
    clients.sort_by_key(|c| c.family != group.family);
    let mut error = "unknownTool";
    for client in clients {
        match target(root, client.id, client.product, client.kind) {
            Ok(skill) => return Ok((client, skill)),
            Err(why) => {
                log.write(
                    "WARN",
                    "skill.source",
                    format_args!("{}/{} 本地 Skill 不可用（{why}）", group.family, client.id),
                );
                error = why;
            }
        }
    }
    Err(error)
}

pub(in crate::setup) fn select(
    remote: &Result<Bundle>,
    root: &Path,
    group: &ModelFamily,
    log: &Diagnostics,
) -> Result<(&'static Client, ResolvedSkill, &'static str)> {
    let family = &group.family;
    let result = remote.as_ref().map_err(|code| *code).and_then(|bundle| {
        let (client, product, kind) = bundle
            .targets()?
            .iter()
            .filter(|t| host_target(t))
            .find_map(|t| {
                CLIENTS
                    .iter()
                    .filter(|c| c.compatible(group))
                    .find_map(|c| {
                        if c.id == "codex" && matches_client(t, "codex", "cli") {
                            Some((c, "codex", "cli"))
                        } else if matches_client(t, c.product, c.kind) {
                            Some((c, c.product, c.kind))
                        } else {
                            None
                        }
                    })
            })
            .ok_or("unavailable")?;
        let skill = bundle.clone().resolve(client.id, product, kind)?;
        Ok((client, skill))
    });
    let (client, skill, source) = match result {
        Ok((client, cli))
            if client.id == "codex"
                && cli.target.kind == "cli"
                && cfg!(any(windows, target_os = "macos")) =>
        {
            // 历史线上清单提供独立 CLI；桌面平台应使用同包的 GUI 和运行时。
            let bundle = remote.as_ref().map_err(|code| *code)?;
            if bundle
                .targets()?
                .iter()
                .any(|t| host_target(t) && matches_client(t, client.product, client.kind))
            {
                (
                    client,
                    bundle
                        .clone()
                        .resolve(client.id, client.product, client.kind)?,
                    "remote",
                )
            } else {
                (
                    client,
                    target(root, client.id, client.product, client.kind)?,
                    "local",
                )
            }
        }
        Ok((client, skill)) => (client, skill, "remote"),
        Err(
            code @ ("missingSkill" | "rateLimited" | "network" | "protocol" | "invalidManifest"
            | "invalidSkill"),
        ) => {
            log.write(
                "WARN",
                "skill.source",
                format_args!("{family} 远程 Skill 不可用（{code}），读取本地 Skill"),
            );
            let (client, skill) = local_client(root, group, log)?;
            (client, skill, "local")
        }
        Err(code) => {
            log.write(
                "WARN",
                "skill.source",
                format_args!("{family} 远程 Skill 拒绝或未声明此目标（{code}）"),
            );
            return Err(code);
        }
    };
    log.write(
        "INFO",
        "skill.source",
        format_args!("{family}/{} 已选择 Skill，来源={source}", client.id),
    );
    Ok((client, skill, source))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn group(family: &str, tools: &[&str]) -> ModelFamily {
        ModelFamily {
            family: family.into(),
            family_name: family.into(),
            tools: tools.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn packaged_skills_select_the_correct_products_when_the_remote_is_unpublished() {
        let dir = tempfile::tempdir().unwrap();
        let log = Diagnostics::new(dir.path());
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../skills");
        for (family, platform, product, kind) in [
            ("gpt", "codex", "codex-desktop", "desktop"),
            ("claude", "claude", "claude-code", "cli"),
            ("gemini", "gemini", "gemini-cli", "cli"),
            ("gemini", "antigravity", "antigravity-cli", "cli"),
        ] {
            let outcome = select(
                &Err("missingSkill"),
                &repo,
                &group(
                    family,
                    &[CLIENTS.iter().find(|c| c.id == platform).unwrap().tool],
                ),
                &log,
            );
            if cfg!(target_os = "linux") && platform == "codex" {
                assert_eq!(outcome.err(), Some("localSkillUnavailable"));
                continue;
            }
            let (client, skill, source) = outcome.unwrap();
            assert_eq!(client.id, platform);
            assert_eq!(source, "local");
            assert_eq!(skill.target.product, product);
            assert_eq!(skill.target.kind, kind);
            assert_eq!(
                skill.bundle.manifest["targets"].as_array().unwrap().len(),
                1
            );
        }
    }

    fn claude(version: &str) -> Bundle {
        let arch = match std::env::consts::ARCH {
            "x86_64" => "x64",
            "aarch64" => "arm64",
            _ => panic!("unsupported test architecture"),
        };
        Bundle {
            instructions: "# 安装说明".into(),
            manifest: json!({"targets":[{"os":std::env::consts::OS,"arch":arch,"product":"claude-code","kind":"cli","version":version,
                "connection":{"protocol":"messages","baseUrl":"https://token-matrix.com"}}]}),
        }
    }

    #[test]
    fn family_skill_chooses_the_client_in_manifest_order() {
        let dir = tempfile::tempdir().unwrap();
        let log = Diagnostics::new(dir.path());
        let mut remote = claude("2.2.2");
        let record = remote.manifest["targets"][0].clone();
        let mut gemini = record.clone();
        gemini["product"] = json!("gemini-cli");
        gemini["connection"]["protocol"] = json!("gemini");
        let mut other_host = gemini.clone();
        other_host["arch"] = json!("other");
        remote.manifest["targets"] = json!([other_host, record, gemini]);
        for tools in [
            ["其他工具", "Gemini CLI", "Claude Code"],
            ["Claude Code", "其他工具", "Gemini CLI"],
        ] {
            let (client, skill, source) =
                select(&Ok(remote.clone()), dir.path(), &group("gpt", &tools), &log).unwrap();
            assert_eq!((client.id, source), ("claude", "remote"));
            assert_eq!(skill.target.product, "claude-code");
        }
    }

    #[test]
    fn prefers_the_current_remote_target_and_falls_back_for_fetch_failures() {
        let dir = tempfile::tempdir().unwrap();
        let log = Diagnostics::new(dir.path());
        let local = claude("1.1.1");
        let path = dir.path().join("setup-claude");
        fs::create_dir(&path).unwrap();
        fs::write(path.join("SKILL.md"), local.instructions).unwrap();
        fs::write(path.join("manifest.json"), local.manifest.to_string()).unwrap();
        let resolve = |remote| {
            select(
                &remote,
                dir.path(),
                &group("claude", &["Claude Code"]),
                &log,
            )
        };
        let (_, current, source) = resolve(Ok(claude("2.2.2"))).unwrap();
        assert_eq!(
            (current.target.version.as_str(), source),
            ("2.2.2", "remote")
        );
        let mut malformed = claude("2.2.2");
        malformed.manifest["targets"] = json!([{}]);
        for remote in [
            Err("network"),
            Err("rateLimited"),
            Err("missingSkill"),
            Err("invalidSkill"),
            Err("invalidManifest"),
            Err("protocol"),
            Ok(claude("invalid")),
            Ok(malformed),
        ] {
            let (_, current, source) = resolve(remote).unwrap();
            assert_eq!(
                (current.target.version.as_str(), source),
                ("1.1.1", "local")
            );
        }
        for code in ["invalidKey", "skillPermission", "withdrawnSkill"] {
            assert_eq!(resolve(Err(code)).err(), Some(code));
        }
        let mut mismatch = claude("2.2.2");
        mismatch.manifest["targets"][0]["product"] = json!("gemini-cli");
        assert_eq!(resolve(Ok(mismatch)).err(), Some("unavailable"));
        let mut empty = claude("2.2.2");
        empty.manifest["targets"] = json!([]);
        assert_eq!(resolve(Ok(empty)).err(), Some("unavailable"));
        let mut untrusted = claude("2.2.2");
        untrusted.manifest["targets"][0]["connection"]["baseUrl"] =
            json!("https://elsewhere.example");
        assert_eq!(resolve(Ok(untrusted)).err(), Some("piGateway"));
        let text = fs::read_to_string(&log.file).unwrap();
        assert!(
            text.contains("来源=remote")
                && text.contains("来源=local")
                && text.contains("missingSkill")
        );
    }

    #[test]
    fn local_lookup_preserves_product_kind_and_architecture() {
        let dir = tempfile::tempdir().unwrap();
        let local = |platform, product, kind| target(dir.path(), platform, product, kind).err();
        assert_eq!(
            local("codex", "codex-desktop", "desktop"),
            Some("localSkillMissing")
        );
        assert_eq!(
            local("../setup-codex", "codex-desktop", "desktop"),
            Some("unknownTool")
        );
        let desktop = dir.path().join("setup-codex");
        fs::create_dir(&desktop).unwrap();
        fs::write(desktop.join("SKILL.md"), "# Desktop").unwrap();
        fs::write(desktop.join("manifest.json"), "incomplete").unwrap();
        assert_eq!(
            local("codex", "codex-desktop", "desktop"),
            Some("localSkillInvalid")
        );
        let mut bundle = claude("1.2.3");
        for (product, kind, arch) in [
            ("codex", "cli", "x64"),
            ("claude-code", "desktop", "x64"),
            ("codex-desktop", "cli", "x64"),
            ("codex-desktop", "desktop", "other"),
        ] {
            let record = &mut bundle.manifest["targets"][0];
            record["product"] = json!(product);
            record["kind"] = json!(kind);
            record["arch"] = json!(arch);
            fs::write(desktop.join("manifest.json"), bundle.manifest.to_string()).unwrap();
            assert_eq!(
                local("codex", "codex-desktop", "desktop"),
                Some("localSkillUnavailable")
            );
        }
    }
}
