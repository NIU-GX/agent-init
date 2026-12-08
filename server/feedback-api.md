# 提交安装反馈 API（v1）

安装助手在用户点击「发送反馈」后，将一次诊断报告提交给 Token Matrix。服务端保存成功后返回反馈编号，支持人员用该编号查找报告。安装等待达到 10 分钟会显示反馈提醒，发送仍由用户触发。

## 请求

| 项目 | 约定 |
| --- | --- |
| 方法与地址 | `POST https://token-matrix.com/v1/feedback`，精确匹配路径，无查询参数 |
| 鉴权头 | `Authorization: Bearer <Token Matrix API Key>`。使用向导当前连接的 Key，`Bearer` 后跟一个空格，Key 为 1–4096 个无空格的 ASCII 可打印字符 |
| 请求格式 | `Content-Type: application/json`，正文为 UTF-8 JSON 对象 |
| 大小上限 | 整个请求体最多 256 KiB（262144 字节），包含日志、其他字段和 JSON 编码开销 |

接收端将同一鉴权头传给 `GET https://token-matrix.com/v1/models`，超时为 10 秒，禁用重定向。该接口返回 HTTP 200，且 JSON 中的 `data` 为数组时鉴权通过；空数组也有效。API Key 只通过请求头传递。

## 请求字段

`family` 和 `categories` 可省略，其他顶层字段都必须出现。标注可空的字段在没有值时传 JSON `null`。没有问题描述或日志时传空字符串。

| 字段 | JSON 类型 | 内容与限制 |
| --- | --- | --- |
| `schemaVersion` | number | 固定为 `1`，表示报告协议版本 |
| `appVersion` | string | 安装助手版本，最多 64 个 UTF-16 码元，例如 `0.1.4` |
| `host` | object | 必须包含 `os` 和 `arch`。`os` 取 `windows`、`macos` 或 `linux`；`arch` 为 CPU 架构，最多 32 个 UTF-16 码元，例如 `x86_64`、`aarch64` |
| `platform` | string 或 null | 选中的安装工具 ID，例如 `codex`、`claude`、`antigravity` 或 `gemini`，最多 64 个 UTF-16 码元 |
| `family` | string 或 null，可省略 | 所选工具对应的模型平台，取自模型目录的 `family`（例如 `gpt`）。最多 64 个 UTF-16 码元。未选平台时传 `null`，旧客户端省略时按 `null` 保存 |
| `stage` | string | 反馈时所处的流程阶段，取值见下表 |
| `elapsedSeconds` | integer 或 null | 从本轮准备或安装开始，到用户发送反馈时的整秒数。取非负安全整数；没有计时上下文时传 `null` |
| `task` | object 或 null | 当前安装任务快照。尚未创建任务时传 `null`，对象字段见下文 |
| `piModel` | string 或 null | 安装助手使用的 Pi 模型调用名，最多 256 个 UTF-16 码元 |
| `clientModel` | string 或 null | 为目标客户端选择或验证的模型调用名，最多 256 个 UTF-16 码元 |
| `categories` | string[]，可省略 | 可多选，最多 5 项。允许 `密钥与权限`、`平台识别`、`下载与安装`、`客户端连接`、`其他`。省略或传 `[]` 表示未选择，保存时去重 |
| `description` | string | 用户填写的问题描述，最多 1000 个 Unicode 码点 |
| `logs` | string | 本次进程最近最多 1024 条脱敏诊断记录，日志内容按 JSON 转义后最多 192 KiB，按时间顺序拼接为一个字符串，换行在 JSON 中编码为 `\n` |

当前桌面客户端按 `family` 和 `platform` 的组合选择任务及模型。没有选中组合时，`task`、`piModel` 和 `clientModel` 均为 `null`。

| `stage` | 对应状态 |
| --- | --- |
| `catalog` | 浏览平台目录 |
| `configuration` | 配置连接或安装选项 |
| `preparing` | 正在处理开始安装或重试请求 |
| `installing` | 安装任务运行中，具体步骤见 `task.phase` |
| `ready` | 客户端已准备就绪 |
| `failed` | 流程出现错误，可能尚未创建任务 |
| `cancelled` | 安装任务已取消 |

当 `task` 为对象时，接收端要求以下三个字符串，并将它们保存到报告。接收端还保存可用的 `id`（可对应日志中的任务编号）、`startedAt`（Unix 毫秒）、`preparation`（install、upgrade 或 reuse）、`downloaded` 和 `total`（字节）、`installed`、`needsArtifacts` 和 `canRetry`（布尔值）。旧报告可以省略这些字段。

| 字段 | 内容 |
| --- | --- |
| `task.phase` | 安装步骤，例如 `detect`、`download`、`install`、`upgrade`、`configure`、`verify`。最长 32 个 UTF-16 码元 |
| `task.status` | 任务状态，例如 `running`、`ready`、`failed`、`cancelled`。最长 32 个 UTF-16 码元 |
| `task.message` | 当前步骤的用户可读说明。最长 1024 个 UTF-16 码元 |

## 请求示例

以下示例表示安装运行了 612 秒，用户在验证连接时主动反馈。将 JSON 保存为 UTF-8 文件 `report.json` 即可用于联调。

```json
{
  "schemaVersion": 1,
  "appVersion": "0.1.4",
  "host": { "os": "windows", "arch": "x86_64" },
  "platform": "codex",
  "family": "gpt",
  "stage": "installing",
  "elapsedSeconds": 612,
  "task": { "phase": "verify", "status": "running", "message": "正在验证客户端连接。" },
  "piModel": "example-pi-model",
  "clientModel": "example-client-model",
  "categories": ["客户端连接"],
  "description": "安装界面停在验证连接，已等待十分钟。",
  "logs": "1796309500.010 INFO [startup] 启动安装助手 0.1.4 windows x86_64\n1796309512.040 INFO [skill.action] codex 执行 verify\n"
}
```

在 PowerShell 中，使用环境变量 `TOKEN_MATRIX_API_KEY` 里的有效 Key 提交示例。

```powershell
Invoke-RestMethod -Method Post `
  -Uri 'https://token-matrix.com/v1/feedback' `
  -Headers @{ Authorization = "Bearer $env:TOKEN_MATRIX_API_KEY" } `
  -ContentType 'application/json; charset=utf-8' `
  -InFile './report.json'
```

## 成功响应

报告保存完成后返回 `201 Created`。响应头为 `Content-Type: application/json` 和 `Cache-Control: no-store`。当前桌面端要求回执正文不超过 1024 字节，且 `id` 为带连字符的 36 位 UUID 字符串。

```json
{ "id": "f46ebee7-9be9-49b2-bd70-f92807ac1b5f" }
```

支持人员按编号读取 `FEEDBACK_DIR/<id>.json`。服务端补充 UTC 接收时间 `receivedAt` 和密钥指纹 `keyFingerprint`（Key 的 SHA-256 摘要前 16 个十六进制字符）。每次成功提交都会生成新编号；若服务端已保存而客户端未收到回执，再次发送可能产生第二份报告。

## 错误响应

当前接收端的错误正文统一为 `{}`，调用方按 HTTP 状态码处理。

| HTTP 状态码 | 原因及处理 |
| --- | --- |
| `400` | JSON 无效或字段校验失败。检查必填字段、显式 `null`、枚举和长度 |
| `401` | Bearer 头缺失、格式错误或模型接口拒绝此 Key。检查鉴权头和 Key |
| `403` | 模型接口拒绝当前 Key 的访问权限。检查账号或密钥权限 |
| `404` | 方法或路径不匹配。使用精确路径 `POST /v1/feedback` |
| `413` | 请求体超过 256 KiB。缩减日志后重新提交 |
| `415` | 媒体类型不匹配。使用 `application/json` |
| `429` | 模型接口限流。稍后重试 |
| `500` | 处理或保存报告失败。服务端检查存储目录权限和磁盘空间 |
| `503` | 鉴权上游不可达、超时、重定向或返回异常响应。检查模型接口后重试 |

