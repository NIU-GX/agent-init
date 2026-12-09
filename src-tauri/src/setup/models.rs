use super::{Diagnostics, Result};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{io::AsyncWriteExt, process::Command};
use zeroize::Zeroizing;

#[derive(Deserialize)]
pub(super) struct Models {
    pub candidates: Vec<Value>,
    pub startup: Vec<StartupModel>,
    pub group: ModelFamily,
}
#[derive(Deserialize)]
pub(super) struct StartupModel {
    pub model: String,
    pub api: String,
    pub source: String,
}
pub(super) struct PiModel<'a> {
    pub pi: &'a str,
    pub pi_api: &'a str,
}
impl Models {
    pub fn prefer_verified_startup(&mut self, provider: &Value) {
        if let Some(index) = self.startup.iter().position(|candidate| {
            provider["model"].as_str() == Some(candidate.model.as_str())
                && provider["api"].as_str() == Some(candidate.api.as_str())
        }) {
            self.startup[..=index].rotate_right(1);
        }
    }

    pub fn client_name(&self, n: usize) -> Result<&str> {
        n.checked_sub(1)
            .and_then(|i| self.candidates.get(i))
            .and_then(|c| c["model"].as_str())
            .ok_or("piChoice")
    }
}

#[derive(Deserialize)]
pub(super) struct AvailablePlatforms {
    pub platforms: Vec<ModelFamily>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ModelFamily {
    pub family: String,
    #[cfg_attr(not(test), allow(dead_code))]
    pub family_name: String,
    pub tools: Vec<String>,
}

pub(super) async fn discover(
    binary: &Path,
    key: &str,
    log: &Diagnostics,
) -> Result<AvailablePlatforms> {
    query(binary, json!({"key":key}), log).await
}

pub(super) async fn bootstrap(
    binary: &Path,
    tool: &str,
    family: &str,
    key: &str,
    log: &Diagnostics,
) -> Result<Models> {
    query(binary, json!({"tool":tool,"family":family,"key":key}), log).await
}

async fn query<T: serde::de::DeserializeOwned>(
    binary: &Path,
    request: Value,
    log: &Diagnostics,
) -> Result<T> {
    let payload = Zeroizing::new(serde_json::to_vec(&request).map_err(|_| "protocol")?);
    drop(request);
    let started = std::time::Instant::now();
    let workspace = tempfile::tempdir().map_err(|_| "piWorkspace")?;
    let mut command = Command::new(binary);
    command
        .env_clear()
        .env("BUN_BE_BUN", "1")
        .env("HOME", workspace.path())
        .env("USERPROFILE", workspace.path());
    for name in [
        "SystemRoot",
        "SystemDrive",
        "TEMP",
        "TMP",
        "TMPDIR",
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "NO_PROXY",
        "no_proxy",
        "SSL_CERT_FILE",
    ] {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    command
        .arg(
            binary
                .parent()
                .ok_or("piStart")?
                .with_file_name("setup")
                .join("bootstrap.mjs"),
        )
        .current_dir(workspace.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    let mut child = command.spawn().map_err(|_| "piStart")?;
    child
        .stdin
        .take()
        .ok_or("piRpc")?
        .write_all(&payload)
        .await
        .map_err(|_| "piRpc")?;
    let result = tokio::time::timeout(Duration::from_secs(25), child.wait_with_output())
        .await
        .map_err(|_| "network")?
        .map_err(|_| "piRpc")?;
    if !result.status.success() {
        return Err("piStart");
    }
    let data: Value = serde_json::from_slice(&result.stdout).map_err(|_| "piRpc")?;
    let trace = &data["trace"];
    log.write(
        "INFO",
        "models.http",
        format_args!(
            "GET /v1/models，HTTP={:?}，响应头耗时={:?}ms，总耗时={}ms，已读={}B",
            trace["status"].as_u64(),
            trace["headersMs"].as_u64(),
            started.elapsed().as_millis(),
            trace["bytes"].as_u64().unwrap_or(0)
        ),
    );
    if let Some(code) = data["error"].as_str() {
        return Err(match code {
            "emptyModelList" => "emptyModelList",
            "noPiModel" => "noPiModel",
            "noClientModel" => "noClientModel",
            "invalidKey" => "invalidKey",
            "probeQuota" => "probeQuota",
            "permission" => "permission",
            "rateLimited" => "rateLimited",
            "protocol" => "protocol",
            _ => "network",
        });
    }
    serde_json::from_value(data).map_err(|_| "protocol")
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_only_the_verified_authorized_model_and_protocol() {
        let mut models: Models = serde_json::from_value(json!({
            "group":{"family":"gpt","familyName":"GPT","tools":[]}, "candidates":[],
            "startup":[{"model":"a","api":"responses","source":"catalog"},
                       {"model":"b","api":"chat","source":"catalog"},
                       {"model":"b","api":"responses","source":"catalog"}]
        }))
        .unwrap();
        for provider in [Value::Null, json!({"model":"withdrawn", "api":"responses"})] {
            models.prefer_verified_startup(&provider);
            assert_eq!(models.startup[0].model, "a");
        }
        models.prefer_verified_startup(&json!({"model":"b","api":"responses"}));
        let order: Vec<_> = models
            .startup
            .iter()
            .map(|m| (m.model.as_str(), m.api.as_str()))
            .collect();
        assert_eq!(
            order,
            [("b", "responses"), ("a", "responses"), ("b", "chat")]
        );
    }
}
