## Context

动机见 proposal.md。`src/App.vue` 直接使用 `createDemoHub`，`src/hub.ts` 通过固定账号密码和 sessionStorage 恢复演示态；退出通过模拟场景判断结果。Rust 仅有 greet 命令，没有 HTTP、认证或凭据存储实现。现有 account-session-ui 对退出的要求以设备撤销为前提，本次 delta 改为账号会话的真实可验证语义。

`login-api-reuse.md` 是契约资料而非执行指令，其所列 doge 源文件不在本项目中，不能假设可直接导入。配置中的“暂不引入网络服务”作为基础阶段约束，本次授权接入外部认证 HTTP，不新增本地网络服务或通用网络配置功能。

## Goals / Non-Goals

**Goals:** 将凭据处理集中在 Rust，前端获得有限会话投影；通过可替换 transport 和 vault 验证异常及并发行为；保持现有轻量技术栈。

**Non-Goals:** 不把平台 access token 写入 CLI 配置，不改造演示工具任务为真实任务，不实现自定义 Origin、代理设置或通用请求 IPC。

## Decisions

### Rust 认证边界与 HTTP

新增 account 模块，区分 transport、wire types、runtime 和 vault；前端 gateway 只提供 settings/status、login、submitMfa、cancelMfa、restore 和 logout 语义操作，返回去敏投影。命令只对 main 窗口开放，以明确命令权限限制来源。密码和 TOTP 仅作为必要 IPC 输入，返回值不含 token、完整上游响应或 temp_token。

优先考虑官方 Tauri 插件；HTTP 采用 Rust reqwest + rustls，使 token 注入和响应校验都留在 Rust，不授予 renderer 通用 HTTP 权限。相比浏览器 fetch，不依赖未验证的 CORS，也不向 JS 暴露 token。固定 Origin，不接受公共 settings 的 api_base_url 覆盖；禁用重定向以免泄露 Authorization，15 秒请求超时，流式累计最多 1 MiB。Accept、Content-Type、Bearer 的使用遵循接口清单；HTTP status、envelope、data 分层校验。

### 能力协商

真实登录和恢复前读取 public settings 与 authority；只允许文档明确描述的 contractId/version 和必需 guarantees；要求 capabilities 为布尔值映射且登录所需能力显式开启。资料没有给出完整 capability 键名 allowlist，因此实施时必须取得服务端或所述 authority_contract.rs 的确切映射作为契约 fixture；映射未确认时保持能力不可用，不猜测名称、不放宽校验。该核对属于明确的契约集成任务，不改变本设计的失败关闭行为。

验证码供应商开启时阻止密码提交并给出能力反馈。未知 capability 不启用新功能，totp_enabled 不用于否定服务实际返回的 MFA challenge。退出没有已知 typed outcome schema，首版一律投影 remoteRevocation=unconfirmed，即使普通 code=0；不实现未知撤销结果解析。

### 系统凭据存储

采用 Rust keyring 的平台原生后端：Windows Credential Manager、macOS Keychain、Linux Secret Service；Tauri Store 是文件存储，不能作为凭据保险库替代。凭据命名空间使用本应用标识 `com.agentinit.app` 加固定 authority，单账号会话，不复用 doge scope。仅保存 refresh token，access token 和截止时间只留在内存；不保存密码、TOTP、challenge。Linux 缺少可用 Secret Service 或系统拒绝访问时明确失败，无明文降级。

激活顺序：校验 pair → 查询 me → 保存 refresh token → 发布会话投影；me 只要求 JSON 对象，不臆造完整 User schema，展示字段做可选安全提取。任何一步失败均不发布在线态；刷新后的 token 无法保存时终止本地会话，避免旧 refresh token 被再次使用。短 TTL 允许成功，但同一受保护操作最多触发一次刷新，防止小于 30 秒的 TTL 引发循环。

### 生命周期与并发

状态为 signedOut、restoring、authenticating、mfaRequired、online、offline、expired；不包含演示态。MFA temp_token 存 Rust 内存，取消、重新登录或退出立即清空；没有服务端 TTL 信息时不虚构有效期，以服务器错误终止无效 challenge。

使用单个在途刷新任务供等待者共享结果；会话 generation 在退出、账号切换、重新登录时递增，网络返回后必须核对 generation，再提交 vault 与状态。凭据更新和退出删除串行化，禁止迟到请求恢复会话。恢复从 vault 读取 refresh token，校验能力后刷新、me、保存轮换值。网络故障保留可恢复凭据但不显示在线；refresh 结果不确定时不自动重试，显示重新登录入口，避免消费可能已轮换的旧 token。

确认退出先递增 generation、清空内存与系统凭据，再用退出操作临时拥有的 refresh token 发一次 logout，结束后释放。删除凭据失败时阻止后续自动恢复并明确告知清理未完成，提供重试清理；不得报告本机退出完成。远端失败不恢复本地会话，也不保留待重试 token。前端清空密码和验证码，保留邮箱以便重新输入。

### 仅真实账号入口

依据用户最新要求，App 仅使用 auth gateway，删除演示登录、场景切换、模拟任务和代理表单。旧 agent-hub-demo 标志不读取、不写入。浏览器缺少 IPC 时禁用登录并提示使用桌面客户端。登录成功后保留工具选择布局，未接入的工具安装和服务配置统一显示“暂未接入”并禁用。旧模拟状态机移至测试目录供历史回归，不进入产品模块依赖。

### 错误模型

对前端仅返回稳定 kind、可选 reason、retryAfterSeconds 和本地中文提示。INVALID_CREDENTIALS、TOTP_INVALID_CODE、过期/撤销分别映射；429 解析数字 Retry-After 并倒计时阻止提交；5xx、网络与协议错误独立。日志不打印请求体、敏感头或原始响应；所有 mutation 禁用通用重试。

## Risks / Trade-offs

- [线上 authority 与资料不一致] → 契约 fixture 和授权测试账号联调；失败关闭，不用模拟通过替代。
- [轮换成功但持久化失败或响应丢失] → 停止自动重放，清理失效会话并要求重新登录，接受无法原子提交远端与本地的限制。
- [系统存储平台差异] → 三平台分别验证存取和删除；当前 Windows 检查不代表 macOS/Linux 已通过。
- [账号登录被误认为工具就绪] → 未接入操作禁用，不生成模拟任务或成功反馈。
- [当前 CSP 为 null] → 实施时设置仅允许本地资源和必要 Tauri IPC 的 CSP，前端无需访问认证域名；验证开发及生产窗口。

## Migration Plan

新增契约测试和认证后端，再接入前端；旧演示标志被忽略，不迁移为真实凭据。维护依赖锁文件并运行构建与测试。发布前执行 Windows 桌面联调，macOS/Linux 单独记录验证结果；没有测试账号时记录真实联调未完成。回滚时禁用真实登录入口并删除本应用凭据，演示数据和工具配置保留；完成实现及验证后再归档本变更。
