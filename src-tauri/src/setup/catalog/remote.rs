use super::{Bundle, CLIENTS, Client, ResolvedSkill, host_target, matches_client};
use crate::setup::models::ModelFamily;
use crate::setup::{Diagnostics, Result, http};
use serde_json::Value;
#[cfg(test)]
use std::ops::Range;

/// 路径是发布者的固定接口，family 或工具名称均不能覆盖请求地址。
pub(in crate::setup) fn endpoint(family: &str) -> Option<&'static str> {
    match family {
        "gpt" | "claude" | "gemini" => Some(SUITE_ENDPOINT),
        _ => None,
    }
}

pub(in crate::setup) const SUITE_ENDPOINT: &str = "https://token-matrix.com/v1/setup/suite";
pub(in crate::setup) const LOCAL_SUITE: &str =
    include_str!("../../../../skills/setup-suite/SKILL.md");

pub(in crate::setup) async fn load_suite(
    log: &Diagnostics,
    endpoint: &'static str,
    request: reqwest::RequestBuilder,
    key: &str,
) -> Result<(&'static str, String)> {
    match read_suite(log, endpoint, request, key).await {
        Ok(doc) => Ok(("remote", doc)),
        Err(code @ ("network" | "missingSkill" | "rateLimited" | "invalidSkill" | "protocol")) => {
            log.write(
                "WARN",
                "skill.source",
                format_args!("{endpoint} 读取失败（{code}），使用随包 Skill"),
            );
            Ok(("local", LOCAL_SUITE.to_owned()))
        }
        Err(code) => Err(code),
    }
}

async fn read_suite(
    log: &Diagnostics,
    endpoint: &'static str,
    request: reqwest::RequestBuilder,
    key: &str,
) -> Result<String> {
    let (status, bytes) = http::get(log, "skill.http", endpoint, request.bearer_auth(key)).await?;
    match status.as_u16() {
        200 => decode_suite(&bytes).inspect_err(|code| {
            log.write(
                "WARN",
                "skill.decode",
                format_args!("{endpoint} 返回的 Skill 无法解析：{code}"),
            );
        }),
        401 => Err("invalidKey"),
        403 => Err("skillPermission"),
        404 => Err("missingSkill"),
        410 => Err("withdrawnSkill"),
        429 => Err("rateLimited"),
        _ => Err("network"),
    }
}

fn decode_suite(bytes: &[u8]) -> Result<String> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| "invalidSkill")?
        .trim_start_matches('\u{feff}');
    let markdown = if text.trim_start().starts_with('{') {
        let value: Value = serde_json::from_str(text).map_err(|_| "invalidSkill")?;
        if value["object"] != "sub2api.setup_skill" || value["platform"] != "suite" {
            return Err("invalidSkill");
        }
        value["data"].as_str().ok_or("invalidSkill")?.to_owned()
    } else {
        text.to_owned()
    };
    let normalized = markdown.replace("\r\n", "\n");
    let (front, _) = normalized
        .strip_prefix("---\n")
        .and_then(|s| s.split_once("\n---\n"))
        .ok_or("invalidSkill")?;
    if !front.lines().any(|line| line == "name: setup-suite") {
        return Err("invalidSkill");
    }
    let manifest = normalized
        .rsplit_once("\n## 发布清单\n")
        .and_then(|(_, block)| block.trim().strip_prefix("```json\n"))
        .and_then(|json| json.strip_suffix("```"))
        .ok_or("invalidSkill")?;
    let manifest: Value = serde_json::from_str(manifest).map_err(|_| "invalidSkill")?;
    for id in ["ccswitch", "orca"] {
        let targets = manifest["components"][id]["targets"]
            .as_array()
            .ok_or("invalidSkill")?;
        let mut seen = std::collections::HashSet::new();
        for target in targets {
            let os = target["os"].as_str();
            let arch = target["arch"].as_str();
            let format = match os {
                Some("windows") if id == "ccswitch" => "msi",
                Some("windows") => "exe",
                Some("macos") => "dmg",
                Some("linux") => "AppImage",
                _ => return Err("invalidSkill"),
            };
            let artifact = &target["artifact"];
            let parse_version = |v: &Value| {
                v.as_str()
                    .and_then(|s| semver::Version::parse(s).ok())
                    .ok_or("invalidSkill")
            };
            if !matches!(arch, Some("x64" | "arm64"))
                || !seen.insert((os, arch))
                || target["format"] != format
                || parse_version(&target["version"])?
                    < parse_version(&target["lifecycle"]["minimum"])?
                || !artifact["sha256"].as_str().is_some_and(|s| {
                    s.len() == 64
                        && s.bytes()
                            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                })
                || !artifact["urls"].as_array().is_some_and(|urls| {
                    !urls.is_empty()
                        && urls.iter().all(|v| {
                            v.as_str()
                                .and_then(|s| reqwest::Url::parse(s).ok())
                                .is_some_and(|url| {
                                    url.scheme() == "https"
                                        && url.username().is_empty()
                                        && url.password().is_none()
                                        && url.fragment().is_none()
                                })
                        })
                })
            {
                return Err("invalidSkill");
            }
        }
        if seen.len() != 6 {
            return Err("invalidSkill");
        }
    }
    Ok(markdown)
}

pub(in crate::setup) fn select(
    bundle: Bundle,
    group: &ModelFamily,
) -> Result<(&'static Client, ResolvedSkill)> {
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
    let (product, kind) = if client.id == "codex"
        && kind == "cli"
        && bundle
            .targets()?
            .iter()
            .any(|t| host_target(t) && matches_client(t, client.product, client.kind))
    {
        (client.product, client.kind)
    } else {
        (product, kind)
    };
    let skill = bundle.resolve(client.id, product, kind)?;
    Ok((client, skill))
}

#[cfg(test)]
fn decode_response(endpoint: &str, bytes: &[u8]) -> Result<Bundle> {
    if let Ok(value) = serde_json::from_slice::<Value>(bytes) {
        if value.get("data").is_some() || value.get("object").is_some() {
            if value["object"] != "sub2api.setup_skill"
                || value["platform"].as_str() != endpoint.rsplit('/').next()
            {
                return Err("invalidSkill");
            }
            let markdown = value["data"].as_str().ok_or("invalidSkill")?;
            return super::published::bundle(markdown);
        }
    }
    decode_bundle(bytes)
}

// 兼容已发布过的 Markdown + JSON 清单与结构化 Bundle。
#[cfg(test)]
pub(super) fn decode_bundle(bytes: &[u8]) -> Result<Bundle> {
    let body = std::str::from_utf8(bytes)
        .map_err(|_| "invalidSkill")?
        .trim_start_matches('\u{feff}');
    let decoded: String;
    let text = if body.trim_start().starts_with('"') {
        decoded = serde_json::from_str(body).map_err(|_| "invalidSkill")?;
        decoded.as_str()
    } else {
        body
    };
    if let Ok(bundle) = serde_json::from_str::<Bundle>(text) {
        return if bundle.instructions.trim().is_empty() || !bundle.manifest["targets"].is_array() {
            Err("invalidSkill")
        } else {
            Ok(bundle)
        };
    }
    if text.lines().any(|line| line.trim_end() == "## 发布清单") {
        return super::published::bundle(text);
    }
    let mut manifest = None;
    let mut lines = text
        .split_inclusive('\n')
        .scan(0, |pos, line| {
            let start = *pos;
            *pos += line.len();
            Some((start, line))
        })
        .peekable();
    while let Some((start, line)) = lines.next() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            let marker_len = trimmed.bytes().take_while(|&c| c == b'`').count();
            let format = trimmed[marker_len..].trim();
            let closing = lines.by_ref().find(|(_, l)| {
                let l = l.trim();
                l.len() >= marker_len && l.bytes().all(|b| b == b'`')
            });
            if let Some((end, last)) = closing {
                if format.eq_ignore_ascii_case("json") {
                    if let Ok(value) = serde_json::from_str::<Value>(&text[start + line.len()..end])
                    {
                        register(&mut manifest, value, start..end + last.len())?;
                    }
                }
            }
        } else if trimmed.starts_with('{') {
            let mut json = serde_json::Deserializer::from_str(&text[start..]).into_iter::<Value>();
            if let Some(Ok(value)) = json.next() {
                let end = start + json.byte_offset();
                register(&mut manifest, value, start..end)?;
                while lines.peek().is_some_and(|(pos, _)| *pos < end) {
                    lines.next();
                }
            }
        }
    }
    let (manifest, range) = manifest.ok_or("invalidManifest")?;
    let instructions = format!("{}{}", &text[..range.start], &text[range.end..]);
    if instructions.trim().is_empty() {
        return Err("invalidSkill");
    }
    Ok(Bundle {
        manifest,
        instructions,
    })
}

#[cfg(test)]
fn register(
    found: &mut Option<(Value, Range<usize>)>,
    value: Value,
    range: Range<usize>,
) -> Result<()> {
    if value["targets"].is_array() {
        if found.is_some() {
            return Err("invalidManifest");
        }
        *found = Some((value, range));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio::{
        io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
        net::TcpListener,
    };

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
    fn preserves_published_instructions_and_version_bounds() {
        let mut release = claude("2.1.310");
        release.instructions = "# 远程自定义安装步骤\nset apiKeyHelper using helperCommand".into();
        release.manifest["targets"][0]["lifecycle"] = json!({
            "minimum":"2.1.310","maximum":"2.1.310","channels":["native","npm","managed"]
        });
        let instructions = release.instructions.clone();
        let policy = release.manifest["targets"][0]["lifecycle"].clone();
        let skill = release.resolve("claude", "claude-code", "cli").unwrap();
        let (minimum, maximum) = skill.target.bounds().unwrap();
        assert_eq!(minimum.to_string(), "2.1.310");
        assert_eq!(maximum.unwrap(), minimum);
        assert_eq!(skill.bundle.manifest["targets"][0]["lifecycle"], policy);
        assert_eq!(skill.bundle.instructions, instructions);
    }

    #[test]
    fn retired_product_is_unavailable_even_if_the_gateway_advertises_it() {
        let mut remote = claude("1.2.3");
        remote.manifest["targets"][0]["product"] = json!("gemini-cli");
        remote.manifest["targets"][0]["connection"]["protocol"] = json!("gemini");
        let group = ModelFamily {
            family: "gemini".into(),
            family_name: "Gemini".into(),
            tools: vec!["Gemini CLI".into(), "Antigravity CLI".into()],
        };
        assert_eq!(select(remote, &group).err(), Some("unavailable"));
    }

    #[test]
    fn family_skill_chooses_the_client_in_manifest_order() {
        let mut remote = claude("2.2.2");
        let record = remote.manifest["targets"][0].clone();
        let mut codex = record.clone();
        codex["product"] = json!("codex");
        codex["connection"]["protocol"] = json!("responses");
        let mut other_host = codex.clone();
        other_host["arch"] = json!("other");
        remote.manifest["targets"] = json!([other_host, record, codex]);
        for tools in [
            ["其他工具", "Codex", "Claude Code"],
            ["Claude Code", "其他工具", "Codex"],
        ] {
            let group = ModelFamily {
                family: "gpt".into(),
                family_name: "GPT".into(),
                tools: tools.map(str::to_owned).to_vec(),
            };
            let (client, skill) = select(remote.clone(), &group).unwrap();
            assert_eq!(client.id, "claude");
            assert_eq!(skill.target.product, "claude-code");
        }
    }

    #[test]
    fn single_file_skills_resolve_through_their_gateway_routes() {
        for (family, tool, product, markdown) in [
            ("gpt", "Codex", "codex-desktop", LOCAL_SUITE),
            ("claude", "Claude Code", "claude-code", LOCAL_SUITE),
            ("gemini", "Antigravity CLI", "antigravity-cli", LOCAL_SUITE),
        ] {
            let route = endpoint(family).unwrap();
            let markdown = markdown.replace("\r\n", "\n").replace('\n', "\r\n");
            let response = json!({"object":"sub2api.setup_skill","platform":route.rsplit('/').next().unwrap(),"data":markdown});
            let doc = decode_suite(&serde_json::to_vec(&response).unwrap()).unwrap();
            let bundle = super::super::component_bundle(&doc, family).unwrap();
            let group = ModelFamily {
                family: family.into(),
                family_name: family.into(),
                tools: vec![tool.into()],
            };
            let result = select(bundle, &group);
            if family == "gpt" && cfg!(target_os = "linux") {
                assert_eq!(result.err(), Some("unavailable"));
                continue;
            }
            let (_, skill) = result.unwrap();
            assert_eq!(skill.target.product, product);
            assert_eq!(skill.bundle.instructions, markdown);
        }
    }

    #[test]
    fn published_responses_resolve_all_three_remote_clients() {
        for (family, tool, product, version, algorithm, markdown) in [
            (
                "gpt",
                "Codex",
                "codex",
                "0.173.0",
                "sha256",
                include_str!("../../../../tests/fixtures/setup/chatgpt.md"),
            ),
            (
                "claude",
                "Claude Code",
                "claude-code",
                "2.1.310",
                "sha256",
                include_str!("../../../../tests/fixtures/setup/claude.md"),
            ),
            (
                "gemini",
                "Antigravity CLI",
                "antigravity-cli",
                "1.5.23",
                "sha512",
                include_str!("../../../../tests/fixtures/setup/gemini.md"),
            ),
        ] {
            let route = endpoint(family).unwrap();
            let mut response = json!({"object":"sub2api.setup_skill",
                "platform":route.rsplit('/').next().unwrap(), "data":markdown});
            let remote = decode_response(route, &serde_json::to_vec(&response).unwrap());
            let bundle = remote.as_ref().unwrap();
            let targets = bundle.targets().unwrap();
            assert_eq!(targets.len(), 6);
            for row in targets {
                let target: super::super::Target = serde_json::from_value(row.clone()).unwrap();
                assert!(target.bounds().is_ok() && target.supports_installation());
                let artifact = &row["artifact"];
                assert!(artifact[algorithm].is_string());
                assert_eq!(artifact["urls"].as_array().unwrap().len(), 2);
                let install = &artifact["install"];
                match product {
                    "codex" => {
                        assert_eq!(install["operation"], "extractExecutable");
                        assert!(
                            artifact["urls"][0].as_str().unwrap().ends_with(&format!(
                                "{}.tar.gz",
                                install["member"].as_str().unwrap()
                            ))
                        );
                    }
                    "antigravity-cli" if row["os"] != "windows" => assert_eq!(
                        install,
                        &json!({"operation":"extractExecutable","member":"antigravity"})
                    ),
                    _ => assert_eq!(install["operation"], "copyExecutable"),
                }
            }
            let group = ModelFamily {
                family: family.into(),
                family_name: family.into(),
                tools: vec![tool.into()],
            };
            let (_, selected) = select(remote.unwrap(), &group).unwrap();
            assert_eq!(selected.target.product, product);
            assert_eq!(selected.target.kind, "cli");
            assert_eq!(selected.target.version, version);
            response["platform"] = json!("other");
            assert!(decode_response(route, &serde_json::to_vec(&response).unwrap()).is_err());
        }
    }

    #[tokio::test]
    #[ignore = "读取线上发布清单，需显式设置 AGENT_INIT_LIVE_SETUP=1"]
    async fn live_setup_with_saved_connection() {
        if std::env::var("AGENT_INIT_LIVE_SETUP").as_deref() != Ok("1") {
            return;
        }
        let key = crate::setup::load_connection()
            .unwrap()
            .expect("桌面端需要已连接的 API Key");
        let client = http::client_builder().https_only(true).build().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let log = Diagnostics::new(dir.path());
        for (family, tool) in [
            ("gpt", "Codex"),
            ("claude", "Claude Code"),
            ("gemini", "Antigravity CLI"),
        ] {
            let url = endpoint(family).unwrap();
            let doc = read_suite(&log, url, client.get(url), &key).await.unwrap();
            let remote = super::super::component_bundle(&doc, family);
            let group = crate::setup::models::ModelFamily {
                family: family.into(),
                family_name: family.into(),
                tools: vec![tool.into()],
            };
            let (_, skill) = select(remote.unwrap(), &group).unwrap();
            println!(
                "{family} {} {} {}",
                skill.target.product, skill.target.kind, skill.target.version
            );
        }
    }

    #[tokio::test]
    async fn authenticates_skill_requests_and_keeps_error_pages_out_of_logs() {
        let dir = tempfile::tempdir().unwrap();
        let log = Diagnostics::new(dir.path());
        let client = http::client_builder().no_proxy().build().unwrap();
        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = server.local_addr().unwrap();
        let url = format!("http://{addr}/v1/setup/suite");
        for (status, body, expected) in [
            ("200 OK", LOCAL_SUITE, Ok(("remote", LOCAL_SUITE))),
            (
                "200 OK",
                "---\nname: setup-suite\n---\n\n## 发布清单\n```json\n{\"components\":{\"ccswitch\":{\"targets\":[]}}}\n```",
                Ok(("local", LOCAL_SUITE)),
            ),
            ("200 OK", "private-error", Ok(("local", LOCAL_SUITE))),
            ("401 Unauthorized", "private-error", Err("invalidKey")),
            ("403 Forbidden", "private-error", Err("skillPermission")),
            ("404 Not Found", "private-error", Ok(("local", LOCAL_SUITE))),
            ("410 Gone", "private-error", Err("withdrawnSkill")),
            (
                "429 Too Many Requests",
                "private-error",
                Ok(("local", LOCAL_SUITE)),
            ),
            (
                "503 Service Unavailable",
                "private-error",
                Ok(("local", LOCAL_SUITE)),
            ),
            ("302 Found", "private-error", Ok(("local", LOCAL_SUITE))),
        ] {
            let request = load_suite(&log, "Skill 测试服务", client.get(&url), "fixture-key");
            let receive = async {
                let (mut socket, _) = server.accept().await.unwrap();
                let mut headers = BufReader::new(&mut socket).lines();
                assert_eq!(
                    headers.next_line().await.unwrap().as_deref(),
                    Some("GET /v1/setup/suite HTTP/1.1")
                );
                let mut authenticated = false;
                while let Some(line) = headers.next_line().await.unwrap() {
                    if line.is_empty() {
                        break;
                    }
                    authenticated |= line.eq_ignore_ascii_case("authorization: Bearer fixture-key");
                }
                assert!(authenticated);
                let response = format!(
                    "HTTP/1.1 {status}\r\nLocation: http://{addr}/other\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                socket.write_all(response.as_bytes()).await.unwrap();
            };
            let (result, ()) = tokio::join!(request, receive);
            assert_eq!(
                result
                    .as_ref()
                    .map(|(source, doc)| (*source, doc.as_str()))
                    .map_err(|code| *code),
                expected
            );
        }
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(50), server.accept())
                .await
                .is_err()
        );
        let recorded = std::fs::read_to_string(log.file).unwrap();
        assert!(!recorded.contains("fixture-key") && !recorded.contains("private-error"));
    }

    #[test]
    fn reads_string_with_markdown_and_one_manifest() {
        let json = r#"{"targets":[],"name":"setup-claude"}"#;
        let md = "# 安装步骤\n\n保留示例\n```json\n{\"example\":true}\n```\n";
        for input in [
            format!("{md}\n```json\r\n{json}\r\n```\r\n"),
            format!("{json}\n{md}"),
            format!("{md}\n{json}"),
        ] {
            for body in [input.clone(), serde_json::to_string(&input).unwrap()] {
                let bundle = decode_bundle(body.as_bytes()).unwrap();
                assert_eq!(bundle.manifest["name"], "setup-claude");
                assert_eq!(bundle.instructions.trim(), md.trim());
            }
        }
        let joined = format!("{md}\n{json}\n{json}");
        assert!(matches!(
            decode_bundle(joined.as_bytes()),
            Err("invalidManifest")
        ));
        assert!(matches!(
            decode_bundle(md.as_bytes()),
            Err("invalidManifest")
        ));
        assert!(matches!(
            decode_bundle(json.as_bytes()),
            Err("invalidSkill")
        ));
        let encoded = serde_json::to_string(
            &json!({"manifest":{"targets":[]},"instructions":md}).to_string(),
        )
        .unwrap();
        assert_eq!(decode_bundle(encoded.as_bytes()).unwrap().instructions, md);
    }

    #[test]
    fn fixes_routes_and_matches_system_product_and_kind() {
        assert_eq!(endpoint("gpt"), Some(SUITE_ENDPOINT));
        assert_eq!(endpoint("claude"), Some(SUITE_ENDPOINT));
        assert_eq!(endpoint("gemini"), Some(SUITE_ENDPOINT));
        assert_eq!(endpoint("https://other.invalid"), None);
        let arch = match std::env::consts::ARCH {
            "x86_64" => "x64",
            "aarch64" => "arm64",
            _ => return,
        };
        let mut target = json!({"os":std::env::consts::OS,"arch": arch,"product":"codex","kind":"desktop",
            "version":"1.2.3","connection":{"baseUrl":"https://token-matrix.com","protocol":"responses"}});
        let channel = match std::env::consts::OS {
            "windows" => "msstore",
            "macos" => "homebrew",
            "linux" => "flatpak",
            _ => return,
        };
        target["lifecycle"] = json!({"minimum":"1.2.3","maximum":"1.2.3","channels":[channel],
            "desktop":{"package":"example.codex","publisher":"EXAMPLE","application":"example.codex","executable":"codex"}});
        let mut bundle = Bundle {
            instructions: "# 安装".into(),
            manifest: json!({"targets":[target.clone()]}),
        };
        let resolved = bundle
            .clone()
            .resolve("codex", "codex-desktop", "desktop")
            .unwrap();
        assert_eq!(resolved.target.product, "codex-desktop");
        assert_eq!(
            resolved.bundle.manifest["targets"][0]["product"],
            "codex-desktop"
        );
        assert_eq!(resolved.target.version, "1.2.3");
        assert_eq!(resolved.bundle.manifest["name"], "setup-codex");
        for (pointer, invalid, expected) in [
            (
                "/connection/baseUrl",
                json!("https://token-matrix.com.example.org"),
                "piGateway",
            ),
            (
                "/connection/baseUrl",
                json!("https://private@token-matrix.com"),
                "piGateway",
            ),
            ("/connection/protocol", json!("messages"), "invalidManifest"),
            ("/lifecycle", Value::Null, "invalidManifest"),
            ("/lifecycle/desktop", Value::Null, "invalidManifest"),
            ("/version", json!("invalid"), "invalidManifest"),
        ] {
            let mut invalid_bundle = bundle.clone();
            *invalid_bundle.manifest["targets"][0]
                .pointer_mut(pointer)
                .unwrap() = invalid;
            assert_eq!(
                invalid_bundle
                    .match_target("codex", "codex-desktop", "desktop")
                    .err(),
                Some(expected)
            );
        }
        assert!(matches!(
            bundle.match_target("codex", "codex-desktop", "cli"),
            Err("unavailable")
        ));
        assert!(matches!(
            bundle.match_target("antigravity", "antigravity-cli", "cli"),
            Err("unavailable")
        ));
        bundle.manifest["targets"]
            .as_array_mut()
            .unwrap()
            .push(target.clone());
        assert!(matches!(
            bundle.match_target("codex", "codex-desktop", "desktop"),
            Err("invalidManifest")
        ));
        target["arch"] = json!("other");
        bundle.manifest["targets"] = json!([target]);
        assert!(matches!(
            bundle.resolve("codex", "codex-desktop", "desktop"),
            Err("unavailable")
        ));
    }

    #[test]
    fn recognizes_native_cli_targets_with_an_exact_version_and_download() {
        let arch = match std::env::consts::ARCH {
            "x86_64" => "x64",
            "aarch64" => "arm64",
            _ => return,
        };
        let mut target = json!({"os":std::env::consts::OS,"arch":arch,"product":"antigravity-cli","kind":"cli","version":"1.2.3",
            "connection":{"baseUrl":"https://token-matrix.com","protocol":"gemini"},
            "artifact":{"urls":["https://publisher.example/agy"],"sha256":"0".repeat(64),"redirectOrigins":[],"install":{"operation":"copyExecutable"}}});
        let available = |record| {
            Bundle {
                instructions: "# 安装".into(),
                manifest: json!({"targets":[record]}),
            }
            .resolve("antigravity", "antigravity-cli", "cli")
            .is_ok()
        };
        assert!(available(target.clone()));
        for (pointer, invalid) in [
            ("/version", json!("latest")),
            ("/artifact/urls", json!([])),
            ("/artifact/urls/0", json!("http://publisher.example/agy")),
            ("/artifact/sha256", json!("invalid")),
            ("/artifact/install", json!({"operation":"extractPackage"})),
        ] {
            let mut changed = target.clone();
            *changed.pointer_mut(pointer).unwrap() = invalid;
            assert!(!available(changed));
        }
        target["artifact"] = Value::Null;
        assert!(!available(target));
    }
}
