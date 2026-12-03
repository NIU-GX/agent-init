use super::{Diagnostics, Result, catalog::Target, pi::api_type};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Deserialize)]
pub(super) struct Models {
    data: Vec<Model>,
}

#[derive(Deserialize)]
struct Model {
    id: String,
    #[serde(default)]
    created: Value,
    #[serde(alias = "runtime_model", alias = "call_name")]
    model: Option<String>,
    #[serde(alias = "engines")]
    compatible_engines: Option<Vec<String>>,
    #[serde(alias = "supported_protocols", alias = "protocols")]
    api_protocols: Option<Vec<String>>,
    capabilities: Option<Vec<String>>,
}

pub(super) struct PiModel<'a> {
    pub pi: &'a str,
    pub pi_api: &'static str,
}

fn family_api(name: &str) -> Option<&'static str> {
    let normalized = name.rsplit('/').next()?.to_ascii_lowercase();
    let name = normalized.as_str();
    if name.starts_with("claude-") {
        Some("anthropic-messages")
    } else if name.starts_with("gemini-") {
        Some("google-generative-ai")
    } else if name.starts_with("gpt-") || ["o1", "o3", "o4"].contains(&name.split('-').next()?) {
        Some("openai-responses")
    } else {
        None
    }
}

fn valid_name(name: &str) -> bool {
    name.len() <= 256
        && name
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-._/:".contains(&c))
}

pub(super) fn diagnostic_name<'a>(name: &'a str, key: &str) -> &'a str {
    if !valid_name(name)
        || name.contains("//")
        || name.contains(key)
        || name
            .split('/')
            .any(|s| s.to_ascii_lowercase().starts_with("sk-"))
    {
        return "[已隐藏]";
    }
    name
}

impl Model {
    // 代理可能省略 created、返回 0，或使用毫秒时间戳。
    fn created_seconds(&self) -> Option<u64> {
        let value = self
            .created
            .as_u64()
            .or_else(|| self.created.as_str()?.parse().ok())?;
        match value {
            1..=9_999_999_999 => Some(value),
            1_000_000_000_000..=9_999_999_999_999 => Some(value / 1000),
            _ => None,
        }
    }

    fn name(&self) -> &str {
        self.model
            .as_deref()
            .map(str::trim)
            .filter(|s| valid_name(s))
            .unwrap_or(self.id.trim())
    }

    fn tools(&self) -> bool {
        self.capabilities.iter().flatten().any(|c| {
            matches!(
                c.as_str(),
                "tools"
                    | "tool_use"
                    | "tool_calling"
                    | "function_calling"
                    | "tool-calling"
                    | "function-calling"
            )
        })
    }

    fn usable(&self) -> bool {
        let name = self.name().to_ascii_lowercase();
        let specialized = |part: &str| {
            matches!(
                part,
                "embedding"
                    | "embeddings"
                    | "rerank"
                    | "image"
                    | "imagen"
                    | "tts"
                    | "whisper"
                    | "transcribe"
                    | "audio"
                    | "video"
                    | "veo"
                    | "realtime"
            )
        };
        valid_name(&name)
            && !name.split(['-', '/', '.', '_']).any(specialized)
            && !self.capabilities.as_ref().is_some_and(|caps| {
                !caps.is_empty() && caps.iter().all(|s| s.split(['-', '_']).any(specialized))
            })
    }

    fn pi_api(&self) -> Option<(&'static str, &'static str)> {
        match &self.api_protocols {
            Some(list) => list
                .iter()
                .find_map(|p| api_type(p).ok())
                .map(|api| (api, "服务声明")),
            None => self
                .compatible_engines
                .iter()
                .flatten()
                .find_map(|engine| {
                    if engine_matches(engine, "gemini") {
                        Some("google-generative-ai")
                    } else if engine_matches(engine, "claude") {
                        Some("anthropic-messages")
                    } else if engine_matches(engine, "codex") {
                        Some("openai-responses")
                    } else if engine.trim().eq_ignore_ascii_case("kimi") {
                        Some("openai-completions")
                    } else {
                        None
                    }
                })
                .map(|api| (api, "兼容引擎"))
                .or_else(|| family_api(self.name()).map(|api| (api, "模型名称推断"))),
        }
    }
}

fn engine_matches(engine: &str, platform: &str) -> bool {
    let engine = engine.trim();
    engine.eq_ignore_ascii_case(platform)
        || match platform {
            "claude" => engine.eq_ignore_ascii_case("claude-code"),
            "gemini" => engine.eq_ignore_ascii_case("gemini-cli"),
            "codex" => engine.eq_ignore_ascii_case("codex-cli"),
            _ => false,
        }
}

// 不同系列的版本号没有共同刻度。日期后缀仅在同版本内比较。
fn series_version(name: &str) -> Option<(&'static str, [u32; 4])> {
    let name = name.rsplit('/').next()?.to_ascii_lowercase();
    let (series, tail) = ["gpt-", "claude-", "gemini-", "o"]
        .iter()
        .find_map(|&prefix| Some((prefix, name.strip_prefix(prefix)?)))?;
    let parts: Vec<_> = tail.split(['-', '.']).collect();
    let first = parts
        .iter()
        .position(|part| part.starts_with(|c: char| c.is_ascii_digit()))?;
    if series != "claude-" && first != 0 {
        return None;
    }
    let mut version = [0; 4];
    let major = parts[first].trim_end_matches('o');
    if major.len() > 2 {
        return None;
    }
    version[0] = major.parse().ok()?;
    for (slot, part) in version[1..3].iter_mut().zip(&parts[first + 1..]) {
        if part.len() > 2 {
            break;
        }
        let Ok(n) = part.parse() else {
            break;
        };
        *slot = n;
    }
    if let Some(last) = parts.last() {
        if last.len() == 8 && last.starts_with("20") {
            version[3] = last.parse().unwrap_or(0);
        } else if let [.., year, month, day] = parts.as_slice() {
            if year.len() == 4 && year.starts_with("20") && month.len() == 2 && day.len() == 2 {
                version[3] = format!("{year}{month}{day}").parse().unwrap_or(0);
            }
        }
    }
    Some((series, version))
}

type Candidate<'a> = (&'a Model, (&'static str, &'static str));

fn keep_newest_timestamp(candidates: &mut Vec<Candidate<'_>>) -> Option<u64> {
    if candidates
        .iter()
        .any(|(m, _)| m.created_seconds().is_none())
    {
        return None;
    }
    let latest = candidates
        .iter()
        .filter_map(|(m, _)| m.created_seconds())
        .max()?;
    candidates.retain(|(m, _)| m.created_seconds() == Some(latest));
    Some(latest)
}

impl Models {
    fn log_catalog_summary(&self, log: &Diagnostics) {
        if !cfg!(debug_assertions) {
            return;
        }
        let (mut gemini, mut openai, mut claude, mut other) = (0, 0, 0, 0);
        let (mut aliases, mut engines, mut protocols, mut neither) = (0, 0, 0, 0);
        for model in &self.data {
            match family_api(model.name()) {
                Some("google-generative-ai") => gemini += 1,
                Some("openai-responses") => openai += 1,
                Some("anthropic-messages") => claude += 1,
                _ => other += 1,
            }
            aliases += usize::from(model.name() != model.id.trim());
            engines += usize::from(model.compatible_engines.is_some());
            protocols += usize::from(model.api_protocols.is_some());
            neither +=
                usize::from(model.compatible_engines.is_none() && model.api_protocols.is_none());
        }
        log.write("INFO", "models.catalog", format_args!(
            "按调用名称识别系列：Gemini={gemini}，GPT/o={openai}，Claude={claude}，其他={other}；使用运行时别名={aliases}，带平台字段={engines}，带协议字段={protocols}，两者都缺少={neither}"
        ));
    }

    pub fn candidates(&self) -> Vec<Value> {
        self.data
            .iter()
            .enumerate()
            .map(|(index, model)| {
                json!({
                    "candidate": index + 1, "id": model.id, "model": model.name(),
                    "engines": model.compatible_engines, "protocols": model.api_protocols,
                    "capabilities": model.capabilities,
                })
            })
            .collect()
    }

    pub fn client_name(&self, candidate: usize) -> Result<&str> {
        candidate
            .checked_sub(1)
            .and_then(|i| self.data.get(i))
            .map(Model::name)
            .ok_or("piChoice")
    }

    pub fn select_pi(
        &self,
        platform: &str,
        target: &Target,
        key: &str,
        log: &Diagnostics,
        tried: &[&str],
    ) -> Result<PiModel<'_>> {
        if self.data.is_empty() {
            return Err("emptyModelList");
        }
        if self.data.iter().any(|m| m.id.trim().is_empty()) {
            return Err("protocol");
        }
        self.log_catalog_summary(log);
        let mut candidates: Vec<Candidate<'_>> = self
            .data
            .iter()
            .filter(|m| m.usable() && !tried.contains(&m.name()))
            .filter_map(|m| Some((m, m.pi_api()?)))
            .collect();
        if candidates.is_empty() {
            // 已发布的旧 Skill 可能是私有模型唯一的 Pi 启动协议来源。
            let api = api_type(&target.connection.protocol).map_err(|_| "noPiModel")?;
            candidates.extend(
                self.data
                    .iter()
                    .filter(|m| {
                        m.usable()
                            && !tried.contains(&m.name())
                            && m.api_protocols.is_none()
                            && target.legacy_models.contains(&m.id)
                            && m.compatible_engines.as_ref().is_none_or(|engines| {
                                engines.iter().any(|e| engine_matches(e, platform))
                            })
                    })
                    .map(|m| (m, (api, "旧 Skill 指定"))),
            );
        }
        let count = candidates.len();
        let dated = keep_newest_timestamp(&mut candidates);
        let mut latest = BTreeMap::new();
        for (series, version) in candidates
            .iter()
            .filter_map(|(m, _)| series_version(m.name()))
        {
            let best = latest.entry(series).or_insert(version);
            *best = (*best).max(version);
        }
        candidates.retain(|(m, _)| series_version(m.name()).is_none_or(|(s, v)| latest[&s] == v));
        let finalist_date = keep_newest_timestamp(&mut candidates);
        let (pi, (pi_api, source)) = candidates
            .into_iter()
            .min_by_key(|(m, _)| (!m.tools(), m.api_protocols.is_none()))
            .ok_or("noPiModel")?;
        log.write(
            "INFO",
            "models.pi",
            format_args!(
                "Pi 启动模型={}，目录 ID={}，协议={pi_api}，协议来源={source}，可选数={count}，可比较创建时间={:?}，系列版本={:?}，声明工具调用={}，优先级=可比较创建时间、系列内数值版本、决选创建时间、工具和协议声明、清单顺序",
                diagnostic_name(pi.name(), key), diagnostic_name(&pi.id, key), dated.or(finalist_date), series_version(pi.name()), pi.tools()
            ),
        );
        Ok(PiModel {
            pi: pi.name(),
            pi_api,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn selected(rows: Value) -> String {
        let models: Models = serde_json::from_value(json!({"data":rows})).unwrap();
        let target =
            serde_json::from_value(json!({"os":"linux","arch":"x64","product":"gemini-cli",
            "connection":{"protocol":"gemini","baseUrl":"https://token-matrix.com"}}))
            .unwrap();
        let data = tempfile::tempdir().unwrap();
        models
            .select_pi(
                "gemini",
                &target,
                "fixture-key",
                &Diagnostics::new(data.path()),
                &[],
            )
            .unwrap()
            .pi
            .to_owned()
    }

    #[test]
    fn pi_prefers_new_models_before_tools_or_catalog_order() {
        for rows in [
            json!([{"id":"gpt-5.9","capabilities":["tools"],"created":1700000000},{"id":"gpt-5.10"}]),
            json!([{"id":"gpt-5.10","created":"unknown"},{"id":"gpt-5.9","capabilities":["tools"]}]),
        ] {
            assert_eq!(selected(rows), "gpt-5.10");
        }
        assert_eq!(
            selected(json!([{"id":"gpt-5.10","created":"1700000000"},
            {"id":"gemini-3-pro","created":1800000000000_u64}])),
            "gemini-3-pro"
        );
        assert_eq!(
            selected(
                json!([{"id":"gpt-5.10"},{"id":"claude-sonnet-4-5","capabilities":["tools"]},
            {"id":"claude-3-7-sonnet","capabilities":["tools"]}])
            ),
            "claude-sonnet-4-5"
        );
        assert_eq!(
            selected(json!([{"id":"gpt-5.2-2025-02-01"},{"id":"gpt-5.2-2025-10-01"}])),
            "gpt-5.2-2025-10-01"
        );
        assert_eq!(
            selected(json!([{"id":"gpt-new-z"},{"id":"gpt-new-a"}])),
            "gpt-new-z"
        );
    }

    #[test]
    fn hides_keys_and_unsafe_names_in_diagnostics() {
        for name in [
            "org/test-credential",
            "org/sk-private",
            "https://private",
            "gpt-test\nWARN",
        ] {
            assert_eq!(diagnostic_name(name, "test-credential"), "[已隐藏]");
        }
        assert_eq!(
            diagnostic_name("org/gpt-4.1", "test-credential"),
            "org/gpt-4.1"
        );
    }

    #[test]
    fn all_catalog_rows_reach_pi_including_cross_family_and_specialized_models() {
        let models: Models = serde_json::from_value(json!({"data":[
            {"id":"gpt-first","engines":["codex"],"capabilities":["tools"]},
            {"id":"gpt-second","call_name":"vendor/GPT-Second"},
            {"id":"embedding-only","protocols":[]}
        ]}))
        .unwrap();
        let target =
            serde_json::from_value(json!({"os":"linux","arch":"x64","product":"gemini-cli",
            "connection":{"protocol":"gemini","baseUrl":"https://token-matrix.com"}}))
            .unwrap();
        let data = tempfile::tempdir().unwrap();
        assert_eq!(
            models
                .select_pi(
                    "gemini",
                    &target,
                    "fixture-key",
                    &Diagnostics::new(data.path()),
                    &[],
                )
                .unwrap()
                .pi,
            "gpt-first"
        );
        assert_eq!(
            models
                .select_pi(
                    "gemini",
                    &target,
                    "fixture-key",
                    &Diagnostics::new(data.path()),
                    &["gpt-first"]
                )
                .unwrap()
                .pi,
            "vendor/GPT-Second"
        );
        assert_eq!(models.candidates().len(), 3);
        assert_eq!(models.client_name(2), Ok("vendor/GPT-Second"));
        assert_eq!(models.client_name(0), Err("piChoice"));
        assert_eq!(models.client_name(4), Err("piChoice"));
    }
    #[test]
    fn gemini_request_with_24_id_only_gpt_rows_keeps_every_candidate() {
        let rows: Vec<_> = (0..24)
            .map(|i| json!({"id":format!("gpt-fixture-{i}")}))
            .collect();
        let models: Models = serde_json::from_value(json!({"data":rows})).unwrap();
        let target = serde_json::from_value(json!({"os":"linux","arch":"x64","product":"gemini-cli",
            "models":["gemini-*"], "connection":{"protocol":"gemini","baseUrl":"https://token-matrix.com"}})).unwrap();
        let data = tempfile::tempdir().unwrap();
        assert_eq!(
            models
                .select_pi(
                    "gemini",
                    &target,
                    "fixture-key",
                    &Diagnostics::new(data.path()),
                    &[],
                )
                .unwrap()
                .pi_api,
            "openai-responses"
        );
        assert_eq!(models.candidates().len(), 24);
        assert_eq!(models.client_name(24), Ok("gpt-fixture-23"));
    }
}
