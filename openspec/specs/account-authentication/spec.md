# account-authentication Specification

## Purpose

为桌面应用建立基于 Token Matrix HTTP 契约的真实账号认证能力，覆盖密码与多因素登录、安全存储、会话恢复和退出结果反馈，使前端仅消费经过校验的身份状态，避免演示标志或无效响应形成真实授权。

## Requirements

### Requirement: Validated authority and transport
客户端 SHALL 使用固定 HTTPS Origin `https://token-matrix.com`，按说明文档的 method、path、JSON body 和 Bearer 规则调用接口；仅接受 HTTP 2xx、`code === 0` 且 data 结构有效的成功响应，限制响应至 1 MiB。持久认证 SHALL 先获取公共设置和 authority，校验 contractId、contractVersion、UTC observedAt、已知能力及 `durable_token_pair_v1`、`atomic_refresh_replay_v1`、`stable_account_reasons_v1` guarantees，不信任未知能力，也不得依据 settings.api_base_url 转发凭据。

#### Scenario: Unsupported authority
- **WHEN** descriptor 缺失、版本不支持或缺少持久认证保证
- **THEN** 阻止持久登录和恢复，显示能力不兼容，不创建会话

#### Scenario: Invalid response
- **WHEN** 返回非 JSON、超大响应、非零 code 或缺失必要 data
- **THEN** 返回协议或服务错误，不将响应认定为登录成功

#### Scenario: Human verification required
- **WHEN** 公共设置开启 Turnstile、Tencent 或 Aliyun captcha
- **THEN** 阻止未实现 proof 的真实密码登录，说明当前客户端不支持所需验证

### Requirement: Password and MFA authentication
客户端 SHALL 调用 `/api/v1/auth/login`，以非空 access token、refresh token 和正数有限 TTL 校验 TokenPair，并在 `/api/v1/auth/me` 返回有效用户 JSON 对象后激活会话；额外用户字段 SHALL 被兼容，缺失展示字段时使用已提交邮箱。MFA challenge SHALL 仅作为待验证状态，temp_token 不暴露给界面。

#### Scenario: Password accepted
- **WHEN** 登录返回有效 TokenPair 且当前用户查询成功
- **THEN** 激活真实会话并投影可展示的用户信息

#### Scenario: MFA required
- **WHEN** 登录返回 requires_2fa 为 true 和非空 temp_token
- **THEN** 请求六位 TOTP，通过 `/api/v1/auth/login/2fa` 完成验证前不得激活会话，取消或重新登录清除 challenge

#### Scenario: Invalid MFA code
- **WHEN** 服务返回 TOTP_INVALID_CODE
- **THEN** 保持待验证状态并允许重输，密码无需再次提交，其他 challenge 失效错误要求重新登录

### Requirement: Private durable session
客户端 SHALL 仅在系统凭据存储中持久化 refresh token，access token 仅保存在 Rust 内存；密码、TOTP 和 challenge SHALL 不持久化。前端存储、IPC 返回值和日志 SHALL 不包含原始 token。系统存储不可用时 SHALL 明确失败，不降级到明文文件。

#### Scenario: Restart restoration
- **WHEN** 启动发现本应用命名空间中的 refresh token
- **THEN** 验证 authority 后刷新并查询当前用户，全部成功后才进入已登录状态，演示存储标志无效

#### Scenario: Secure storage failure
- **WHEN** 新 token pair 无法写入系统凭据存储
- **THEN** 不激活会话，清除待提交的内存凭据并提示安全存储失败

### Requirement: Refresh and session invalidation
客户端 SHALL 在 access token 剩余不足 30 秒或已经过期时按需刷新；并发刷新合并为一次请求，成功后保存轮换的 token pair。失效或撤销 reason SHALL 清理本地凭据并要求重新登录；网络故障 SHALL 暂停受保护操作，不自动重放结果不确定的 refresh。

#### Scenario: Concurrent refresh
- **WHEN** 多个受保护请求同时发现 token 即将过期
- **THEN** 共享一次 refresh 结果，使用更新后的会话，不重复消费旧 refresh token

#### Scenario: Revoked session
- **WHEN** 返回 REFRESH_TOKEN_INVALID、REFRESH_TOKEN_EXPIRED、TOKEN_EXPIRED、REFRESH_TOKEN_REUSED 或 TOKEN_REVOKED
- **THEN** 清理本地会话并显示需要重新登录

#### Scenario: Logout races refresh
- **WHEN** 退出或切换账号后旧登录或刷新请求才完成
- **THEN** 丢弃旧结果，不恢复旧账号会话或写回其凭据

### Requirement: Honest logout and errors
客户端 SHALL 在确认退出后先清除本地会话及系统凭据，再使用仅为该退出操作临时保留的 refresh token 尝试 `/api/v1/auth/logout`；无可验证 typed outcome 时只报告远端撤销未确认，不声称已撤销 CLI 设备凭据。错误 SHALL 按 HTTP status 和 reason 映射，不依赖上游自由文本，不自动重放认证 mutation。

#### Scenario: Ordinary logout success
- **WHEN** logout 返回普通成功 envelope 或网络失败
- **THEN** 本机保持退出，显示远端撤销未确认，不恢复旧凭据

#### Scenario: Rate limited
- **WHEN** 接口返回 HTTP 429 且 Retry-After 为数字秒数
- **THEN** 展示限流反馈并在等待期内阻止重复提交，无有效值时提供稍后手动重试
