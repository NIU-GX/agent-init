# 反馈接收端

客户端和网关对接请参阅[提交安装反馈 API（v1）](feedback-api.md)，其中包含字段约束、请求示例、成功回执和错误码。

桌面安装包向 `https://token-matrix.com/v1/feedback` 提交反馈。发布支持此功能的安装包前，将本目录中的 Node.js 服务部署到网关所在服务器，或在已有网关中实现相同契约。

## 启动与接入

同一服务提供 `GET /v1/setup/suite`。部署时保留仓库相对路径 `skills/setup-suite/SKILL.md`，将该精确路由连同 Authorization 请求头转发至本进程。接口沿用模型目录的 Key 鉴权，响应契约见[套件 Skill](../skills/README.md)。

服务需要 Node.js 22.20 或以上版本，无 npm 依赖。为服务账号准备私有持久化目录，放在网站静态目录之外。在 Linux 上可用以下命令启动，由现有进程管理器保持运行。

```sh
FEEDBACK_DIR=/var/lib/token-matrix/feedback PORT=8787 node server/feedback.mjs
```

在 token-matrix.com 的 HTTPS 反向代理上，将精确路由 `/v1/feedback` 转发到 `http://127.0.0.1:8787/v1/feedback`，保留 Authorization、Content-Type 和请求体。接入现有 API 限流策略，避免在代理日志中记录鉴权头和正文。接收端仅监听回环地址，需能访问同域现有的 `GET /v1/models`。由运维侧按支持周期清理报告。

## 请求与回执

客户端发送 `POST /v1/feedback`，使用 `Content-Type: application/json` 和 `Authorization: Bearer <Token Matrix Key>`。上限为 256 KiB。v1 请求字段如下。

| 字段 | 内容 |
| --- | --- |
| schemaVersion / appVersion | 协议版本 1 和桌面安装包版本 |
| host | os 和 arch，例如 windows、x86_64 |
| platform / family | 安装工具 ID 和模型平台，两者均可空，旧客户端可省略 family |
| stage | 当前页面或安装状态 |
| elapsedSeconds / task | 可空的等待秒数和任务快照 |
| piModel / clientModel | 已选模型名，尚未选定时为 null |
| categories | 可选的问题类型数组，支持多选 |
| description / logs | 用户填写的问题，以及本次进程最近 256 条诊断记录 |

接收端用同一 Bearer Key 向现有模型接口鉴权，报告保存后返回 HTTP 201 和 `{"id":"<UUID>"}`。支持人员根据该编号读取 `FEEDBACK_DIR/<UUID>.json`。文件包含接收时间及用于关联反馈的 Key 指纹（SHA-256 前 16 个十六进制字符），原始 Key 仅用于请求鉴权。

格式错误返回 400，请求过大返回 413，媒体类型错误返回 415。密钥无效、无权访问、限流分别返回 401、403、429。鉴权服务异常返回 503，写入失败返回 500。
