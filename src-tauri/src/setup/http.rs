use super::{Diagnostics, Result, catalog::MAX_RESPONSE};
use reqwest::{Client, ClientBuilder, RequestBuilder, StatusCode};
use std::{
    error::Error,
    fmt, io,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
struct Connection {
    started: OnceLock<Instant>,
    ready: OnceLock<Instant>,
}

impl fmt::Display for Connection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.started.get(), self.ready.get()) {
            (Some(began), Some(ready)) => write!(
                f,
                "新连接已就绪，建连耗时={}ms",
                ready.duration_since(*began).as_millis()
            ),
            (Some(_), None) => f.write_str("连接器已开始，尚未确认建连完成"),
            _ => f.write_str("未观测到新建连接，可能复用了连接池"),
        }
    }
}

tokio::task_local! { static CONNECTION: Arc<Connection>; }

pub(super) fn client_builder() -> ClientBuilder {
    let builder = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT);
    if cfg!(debug_assertions) {
        // 在真实连接器上取时间点，保留连接池、DNS、TLS 和代理的原有行为。
        builder.connector_layer(tower::ServiceBuilder::new().map_future(|future| {
            let observed = CONNECTION.try_with(Arc::clone).ok();
            if let Some(conn) = &observed {
                conn.started.get_or_init(Instant::now);
            }
            async move {
                let result: std::result::Result<_, _> = future.await;
                if result.is_ok() {
                    if let Some(conn) = observed {
                        conn.ready.get_or_init(Instant::now);
                    }
                }
                result
            }
        }))
    } else {
        builder
    }
}

pub(super) async fn get(
    log: &Diagnostics,
    stage: &'static str,
    endpoint: &'static str,
    builder: RequestBuilder,
) -> Result<(StatusCode, Vec<u8>)> {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let (client, request) = builder.build_split();
    let request = request.map_err(|_| "protocol")?;
    let timeout = request.timeout().copied().unwrap_or(REQUEST_TIMEOUT);
    log.write(
        "INFO",
        stage,
        format_args!(
            "请求#{id} GET {endpoint}，建连上限={}ms，总上限={}ms",
            CONNECT_TIMEOUT.as_millis(),
            timeout.as_millis()
        ),
    );
    let start = Instant::now();
    let conn = Arc::new(Connection::default());
    let send = client.execute(request);
    let result = if cfg!(debug_assertions) {
        CONNECTION.scope(conn.clone(), send).await
    } else {
        send.await
    };
    let mut response = result.map_err(|error| {
        log.write(
            "WARN",
            stage,
            format_args!(
                "请求#{id} 未收到响应头，{conn}，总耗时={}ms，{}",
                start.elapsed().as_millis(),
                failure(&error)
            ),
        );
        "network"
    })?;
    let status = response.status();
    log.write(
        if status.is_success() { "INFO" } else { "WARN" },
        stage,
        format_args!(
            "请求#{id} 已收到响应头，HTTP {}，{conn}，总耗时={}ms",
            status.as_u16(),
            start.elapsed().as_millis()
        ),
    );
    let mut body = Vec::new();
    if status.is_success() {
        let headers_at = Instant::now();
        while let Some(chunk) = response.chunk().await.map_err(|error| {
            log.write(
                "WARN",
                stage,
                format_args!(
                    "请求#{id} 读取响应体失败，HTTP {}，已读={}B，读体耗时={}ms，总耗时={}ms，{}",
                    status.as_u16(),
                    body.len(),
                    headers_at.elapsed().as_millis(),
                    start.elapsed().as_millis(),
                    failure(&error)
                ),
            );
            "network"
        })? {
            if chunk.len() > MAX_RESPONSE - body.len() {
                log.write(
                    "WARN",
                    stage,
                    format_args!("请求#{id} 响应体超过 {MAX_RESPONSE}B"),
                );
                return Err("protocol");
            }
            body.extend_from_slice(&chunk);
        }
        log.write(
            "INFO",
            stage,
            format_args!(
                "请求#{id} 响应体读取完成，已读={}B，总耗时={}ms",
                body.len(),
                start.elapsed().as_millis()
            ),
        );
    }
    Ok((status, body))
}

fn failure(error: &reqwest::Error) -> String {
    let kind = if error.is_timeout() {
        "超时"
    } else if error.is_connect() {
        "建连失败"
    } else {
        "传输失败"
    };
    let mut summary = kind.to_owned();
    let mut source = error.source();
    while let Some(cause) = source {
        if let Some(io) = cause.downcast_ref::<io::Error>() {
            summary.push_str(&format!("，I/O={:?}", io.kind()));
            if let Some(code) = io.raw_os_error() {
                summary.push_str(&format!("，系统错误码={code}"));
            }
            // io::Error::source 可能跳过内层错误本身。
            if let Some(inner) = io.get_ref() {
                source = Some(inner);
                continue;
            }
        } else if let Some(tls) = cause.downcast_ref::<rustls::Error>() {
            let label = match tls {
                rustls::Error::InvalidCertificate(rustls::CertificateError::UnknownIssuer) => {
                    "证书签发方不受信任"
                }
                rustls::Error::InvalidCertificate(_) => "证书验证失败",
                _ => "握手或协议错误",
            };
            summary.push_str(&format!("，TLS={label}"));
        } else if cause.to_string() == "dns error" {
            // hyper-util 的 DNS 错误类型未导出。只映射其固定标签，不输出外部错误文本。
            summary.push_str("，DNS 解析失败");
        }
        source = cause.source();
    }
    summary
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use tokio::{io::AsyncWriteExt, net::TcpListener};

    #[tokio::test]
    async fn identifies_dns_errors_without_printing_resolver_details() {
        struct FailingDns;
        impl reqwest::dns::Resolve for FailingDns {
            fn resolve(&self, _: reqwest::dns::Name) -> reqwest::dns::Resolving {
                Box::pin(async { Err(io::Error::other("private-resolver-details").into()) })
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let request = client_builder()
            .no_proxy()
            .dns_resolver(Arc::new(FailingDns))
            .build()
            .unwrap()
            .get("https://fixture.invalid/");
        let result = get(
            &Diagnostics::new(dir.path()),
            "models.http",
            "测试接口",
            request,
        )
        .await;
        assert_eq!(result.unwrap_err(), "network");
        let text = std::fs::read_to_string(dir.path().join("logs/setup.log")).unwrap();
        assert!(text.contains("DNS 解析失败") && !text.contains("private-resolver-details"));
    }

    async fn stalled_request(scheme: &str, reply: &[u8]) -> String {
        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!(
            "{scheme}://{}/?token=private-query",
            server.local_addr().unwrap()
        );
        let dir = tempfile::tempdir().unwrap();
        let log = Diagnostics::new(dir.path());
        let request = client_builder()
            .no_proxy()
            .build()
            .unwrap()
            .get(url)
            .bearer_auth("private-credential")
            .timeout(Duration::from_millis(350));
        let call = get(&log, "models.http", "测试接口", request);
        let (result, ()) = tokio::join!(call, async {
            let (mut socket, _) = server.accept().await.unwrap();
            if !reply.is_empty() {
                socket.write_all(reply).await.unwrap();
            }
            // 让对端保持连接直到请求自身超时。
            tokio::time::sleep(Duration::from_millis(500)).await;
            drop(socket);
        });
        assert_eq!(result.unwrap_err(), "network");
        let text = std::fs::read_to_string(dir.path().join("logs/setup.log")).unwrap();
        for secret in [
            "private-query",
            "private-credential",
            "private-body",
            "private-header",
        ] {
            assert!(!text.contains(secret));
        }
        assert!(text.contains("总上限=350ms") && text.contains("超时"));
        text
    }

    #[tokio::test]
    async fn distinguishes_waiting_for_headers_from_incomplete_tls() {
        let text = stalled_request("http", b"").await;
        assert!(text.contains("未收到响应头，新连接已就绪"));
        let text = stalled_request("https", b"").await;
        assert!(text.contains("未收到响应头，连接器已开始，尚未确认建连完成"));
    }

    #[tokio::test]
    async fn identifies_stalled_body_and_redacts_its_contents() {
        let text = stalled_request(
            "http",
            b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nX-Test: private-header\r\n\r\nprivate-body",
        )
        .await;
        assert!(text.contains("读取响应体失败，HTTP 200，已读=12B"));
    }

    #[tokio::test]
    async fn reports_connection_refused_with_os_error() {
        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = server.local_addr().unwrap();
        drop(server);
        let dir = tempfile::tempdir().unwrap();
        let request = client_builder()
            .no_proxy()
            .build()
            .unwrap()
            .get(format!("http://{address}"));
        let error = get(
            &Diagnostics::new(dir.path()),
            "models.http",
            "测试接口",
            request,
        )
        .await
        .unwrap_err();
        assert_eq!(error, "network");
        let text = std::fs::read_to_string(dir.path().join("logs/setup.log")).unwrap();
        assert!(text.contains("I/O=ConnectionRefused") && text.contains("系统错误码="));
    }
}
