use super::{CLIENTS, Client, ResolvedSkill};
use crate::setup::{Diagnostics, Result, models::ModelFamily};
use std::{fs, path::Path};

pub(in crate::setup) fn target(
    root: &Path,
    platform: &str,
    product: &str,
    kind: &str,
) -> Result<ResolvedSkill> {
    let folder = root.join(match platform {
        "codex" => "setup-codex",
        "claude" => "setup-claude",
        "gemini" | "antigravity" => "setup-gemini",
        _ => return Err("unknownTool"),
    });
    let markdown = fs::read_to_string(folder.join("SKILL.md")).map_err(|_| "localSkillMissing")?;
    let bundle = super::published::bundle(&markdown).map_err(|_| "localSkillInvalid")?;
    bundle
        .resolve(platform, product, kind)
        .map_err(|code| match code {
            "unavailable" => "localSkillUnavailable",
            _ => "localSkillInvalid",
        })
}

pub(in crate::setup) fn local_client(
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
    fn local_skills_select_the_correct_products() {
        let dir = tempfile::tempdir().unwrap();
        let log = Diagnostics::new(dir.path());
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../skills");
        for (family, platform, product, kind) in [
            ("gpt", "codex", "codex-desktop", "desktop"),
            ("claude", "claude", "claude-code", "cli"),
            ("gemini", "gemini", "gemini-cli", "cli"),
            ("gemini", "antigravity", "antigravity-cli", "cli"),
        ] {
            let outcome = local_client(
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
            let (client, skill) = outcome.unwrap();
            assert_eq!(client.id, platform);
            assert_eq!(skill.target.product, product);
            assert_eq!(skill.target.kind, kind);
            assert_eq!(
                skill.bundle.manifest["targets"].as_array().unwrap().len(),
                1
            );
        }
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
        assert_eq!(
            local("codex", "codex-desktop", "desktop"),
            Some("localSkillInvalid")
        );
        let mut manifest = json!({"targets":[{"os":std::env::consts::OS}]});
        for (product, kind, arch) in [
            ("codex", "cli", "x64"),
            ("claude-code", "desktop", "x64"),
            ("codex-desktop", "cli", "x64"),
            ("codex-desktop", "desktop", "other"),
        ] {
            let record = &mut manifest["targets"][0];
            record["product"] = json!(product);
            record["kind"] = json!(kind);
            record["arch"] = json!(arch);
            fs::write(
                desktop.join("SKILL.md"),
                format!("# Test\n## 发布清单\n```json\n{manifest}\n```"),
            )
            .unwrap();
            assert_eq!(
                local("codex", "codex-desktop", "desktop"),
                Some("localSkillUnavailable")
            );
        }
    }
}
