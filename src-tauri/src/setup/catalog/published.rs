use super::Bundle;
use crate::setup::Result;
use serde_json::{Value, json};

// 网关的 data 是 Markdown。只从“发布清单”读取目标，说明正文可能含有示例命令和网址。
pub(super) fn bundle(markdown: &str) -> Result<Bundle> {
    let offset = markdown
        .split_inclusive('\n')
        .take_while(|line| line.trim_end() != "## 发布清单")
        .map(str::len)
        .sum();
    let (instructions, section) = markdown.split_at(offset);
    let (_, release) = section.split_once('\n').ok_or("invalidManifest")?;
    let release = release.replace("\r\n", "\n");
    if instructions.trim().is_empty() {
        return Err("invalidSkill");
    }
    let release = release.trim();
    if let Some(json) = release.strip_prefix("```json\n") {
        let raw = json.strip_suffix("\n```").ok_or("invalidManifest")?;
        let manifest: Value = serde_json::from_str(raw).map_err(|_| "invalidManifest")?;
        if !manifest["targets"].is_array() {
            return Err("invalidManifest");
        }
        return Ok(Bundle {
            manifest,
            instructions: instructions.into(),
        });
    }
    let field = |prefix: &str| {
        release
            .lines()
            .find_map(|line| line.trim().strip_prefix(prefix))
            .ok_or("invalidManifest")
    };
    let product_line = field("- 产品 ")?;
    let product = quoted(product_line)?;
    let version = after(product_line, "目标版本 ")?;
    let minimum = after(product_line, "minimum ")?;
    let maximum = product_line
        .split_once("maximum ")
        .map(|(_, text)| quoted(text))
        .transpose()?;
    let channels: Vec<_> = product_line
        .split_once("渠道 ")
        .ok_or("invalidManifest")?
        .1
        .trim_end_matches('。')
        .split('、')
        .map(quoted)
        .collect::<Result<_>>()?;
    let connection = field("- 连接：")?;
    let base = after(connection, "`baseUrl` 为 ")?;
    let protocol = after(connection, "协议 ")?;
    let action = field("- 安装动作：")?;
    let adapter = match field("- 适配器：") {
        Ok(text) => quoted(text)?,
        Err(_) if product == "antigravity-cli" => "antigravity-cli-gemini",
        Err(code) => return Err(code),
    };
    let redirects = match field("- 官方备用地址会重定向到 ") {
        Ok(text) => vec![quoted(text)?],
        Err(_) => vec![],
    };

    let mut rows = release
        .lines()
        .map(str::trim)
        .skip_while(|line| !line.starts_with("| 系统 | 架构 |"));
    rows.next().ok_or("invalidManifest")?;
    rows.next()
        .filter(|line| line.starts_with("| --- |"))
        .ok_or("invalidManifest")?;
    let mut targets = Vec::new();
    for line in rows.take_while(|line| line.starts_with('|')) {
        let cells: Vec<_> = line
            .strip_prefix('|')
            .and_then(|l| l.strip_suffix('|'))
            .ok_or("invalidManifest")?
            .split('|')
            .map(str::trim)
            .collect();
        let [os, arch, mirror, upstream, checksum] = cells.as_slice() else {
            return Err("invalidManifest");
        };
        let (algorithm, checksum) = checksum.split_once(' ').ok_or("invalidManifest")?;
        if !matches!(algorithm, "sha256" | "sha512") {
            return Err("invalidManifest");
        }
        let install = install_file(product, action, os, arch)?;
        targets.push(json!({ "os":os, "arch":arch, "product":product, "kind":"cli", "adapter":adapter,
            "version":version, "lifecycle":{"minimum":minimum, "maximum":maximum, "channels":channels},
            "connection":{"baseUrl":base, "protocol":protocol},
            "artifact":{"urls":[mirror, upstream], "redirectOrigins":redirects,
                (algorithm):quoted(checksum)?, "install":install}
        }));
    }
    if targets.is_empty() {
        return Err("invalidManifest");
    }
    Ok(Bundle {
        manifest: json!({"targets": targets}),
        instructions: instructions.to_owned(),
    })
}

fn quoted(text: &str) -> Result<&str> {
    text.trim_start()
        .strip_prefix('`')
        .and_then(|s| s.split_once('`'))
        .map(|(value, _)| value)
        .filter(|s| !s.is_empty())
        .ok_or("invalidManifest")
}

fn after<'a>(text: &'a str, label: &str) -> Result<&'a str> {
    quoted(text.split_once(label).ok_or("invalidManifest")?.1)
}

fn install_file(product: &str, action: &str, os: &str, arch: &str) -> Result<Value> {
    let (operation, member) = match product {
        "codex" => (
            quoted(action)?,
            Some(after(action, &format!("{os} {arch}："))?),
        ),
        "claude-code" => (quoted(action)?, None),
        "antigravity-cli" if os == "windows" => (after(action, "Windows 为 ")?, None),
        "antigravity-cli" if matches!(os, "macos" | "linux") => (
            after(action, "macOS 和 Linux 为 ")?,
            Some(after(action, "归档成员 ")?),
        ),
        _ => return Err("invalidManifest"),
    };
    match (operation, member) {
        ("copyExecutable", None) => Ok(json!({"operation":operation})),
        ("extractExecutable", Some(member)) => Ok(json!({"operation":operation,"member":member})),
        _ => Err("invalidManifest"),
    }
}
