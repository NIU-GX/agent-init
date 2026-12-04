use super::{Result, Setup, catalog, load_connection};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const ENDPOINT: &str = "https://token-matrix.com/v1/feedback";

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Stage {
    Catalog,
    Configuration,
    Preparing,
    Installing,
    Ready,
    Failed,
    Cancelled,
}

pub(super) async fn send(
    setup: &Setup,
    platform: Option<String>,
    family: Option<String>,
    categories: Vec<String>,
    description: String,
    stage: Stage,
    elapsed_seconds: Option<u64>,
) -> Result<Value> {
    if description.chars().count() > 1000
        || platform.as_deref().is_some_and(|id| !catalog::valid_id(id))
        || family
            .as_deref()
            .is_some_and(|id| id.encode_utf16().count() > 64)
    {
        return Err("protocol");
    }
    let key = load_connection()?.ok_or("feedbackKey")?;
    if key.is_empty() || key.len() > 4096 || !key.bytes().all(|c| c.is_ascii_graphic()) {
        return Err("feedbackKey");
    }
    let (task, models) = match (platform.as_deref(), family.as_deref()) {
        (Some(tool), Some(family)) => {
            let task = setup
                .jobs
                .lock()
                .await
                .get(tool)
                .filter(|job| super::job_family(job) == Some(family))
                .map(|job| job.snapshot());
            (task, setup.log.report_models(tool, family))
        }
        _ => (None, Default::default()),
    };
    let report = json!({
        "schemaVersion": 1,
        "appVersion": env!("CARGO_PKG_VERSION"),
        "host": { "os": std::env::consts::OS, "arch": std::env::consts::ARCH },
        "platform": platform,
        "family": family,
        "stage": stage,
        "elapsedSeconds": elapsed_seconds,
        "task": task,
        "piModel": models.pi_model,
        "clientModel": models.client_model,
        "categories": categories,
        "description": description.replace(key.as_str(), "[已隐藏]"),
        "logs": setup.log.report().replace(key.as_str(), "[已隐藏]"),
    });
    post_report(setup.client.post(ENDPOINT), &key, &report).await
}

async fn post_report(request: reqwest::RequestBuilder, key: &str, report: &Value) -> Result<Value> {
    let mut response = request
        .bearer_auth(key)
        .json(report)
        .send()
        .await
        .map_err(|_| "feedbackNetwork")?;
    match response.status().as_u16() {
        201 => {}
        401 | 403 => return Err("feedbackKey"),
        429 => return Err("rateLimited"),
        _ => return Err("feedbackService"),
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "feedbackNetwork")? {
        if chunk.len() > 1024 - bytes.len() {
            return Err("feedbackService");
        }
        bytes.extend_from_slice(&chunk);
    }
    let receipt: Value = serde_json::from_slice(&bytes).map_err(|_| "feedbackService")?;
    let id = receipt["id"]
        .as_str()
        .filter(|id| {
            id.len() == 36
                && id.bytes().enumerate().all(|(index, c)| {
                    if matches!(index, 8 | 13 | 18 | 23) {
                        c == b'-'
                    } else {
                        c.is_ascii_hexdigit()
                    }
                })
        })
        .ok_or("feedbackService")?;
    Ok(json!(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    #[tokio::test]
    async fn submits_authenticated_json_and_requires_a_receipt() {
        let client = crate::setup::http::client_builder()
            .no_proxy()
            .build()
            .unwrap();
        let id = "f46ebee7-9be9-49b2-bd70-f92807ac1b5f";
        for (status, body, expected) in [
            ("201 Created", json!({"id":id}).to_string(), Ok(json!(id))),
            ("201 Created", "{}".into(), Err("feedbackService")),
            ("401 Unauthorized", "{}".into(), Err("feedbackKey")),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}/v1/feedback", listener.local_addr().unwrap());
            let report = json!({"stage":"installing"});
            let send = post_report(client.post(url), "fixture-key", &report);
            let receive = async {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut bytes = Vec::new();
                let mut buf = [0u8; 1024];
                while !bytes.ends_with(report.to_string().as_bytes()) {
                    let n = socket.read(&mut buf).await.unwrap();
                    assert!(n > 0 && bytes.len() < 4096);
                    bytes.extend_from_slice(&buf[..n]);
                }
                let request = std::str::from_utf8(&bytes).unwrap();
                assert!(request.starts_with("POST /v1/feedback HTTP/1.1"));
                let (headers, payload) = request.split_once("\r\n\r\n").unwrap();
                assert!(
                    headers
                        .to_lowercase()
                        .contains("authorization: bearer fixture-key")
                );
                assert_eq!(serde_json::from_str::<Value>(payload).unwrap(), report);
                socket
                    .write_all(
                        format!(
                            "HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n{body}",
                            body.len()
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
            };
            let (result, ()) = tokio::join!(send, receive);
            assert_eq!(result, expected);
        }
    }
}
