## Why

原登录和会话恢复依赖演示账号、模拟延迟及 sessionStorage 标志，无法完成平台账号认证。依据 `login-api-reuse.md` 的 HTTP 契约接入真实登录，并按用户最新要求移除产品演示模式，避免把账号登录成功误认为工具连接已验证。

## What Changes

- 通过 Rust 对接 Token Matrix 的公共设置、邮箱密码登录、TOTP MFA、当前用户、刷新和退出接口。
- 增加 Desktop authority 校验、系统凭据存储、跨启动恢复、单次并发刷新和结构化错误映射。
- 调整登录界面、MFA 输入和退出反馈，移除演示登录、场景开关、模拟任务及模拟代理表单；未接入的工具操作禁用并标明“暂未接入”。
- 不包含注册、找回密码、OAuth、撤销全部会话、CLI 凭据下发、工具安装或服务档案真实对接；不复制 doge 的 audience、device ID 或 vault scope。

## Capabilities

### New Capabilities
- `account-authentication`: HTTP 契约校验、能力协商、密码及 MFA 认证、安全会话生命周期。

### Modified Capabilities
- `account-session-ui`: 仅真实账号登录、MFA 交互、退出本机会话和远端撤销结果反馈，以及未接入功能的真实状态。

## Impact

- 前端：`src/App.vue` 及认证 gateway；历史 hub 移至 `tests/support/`，继续使用 Vue Composition API，不引入路由或状态管理库。
- Rust：`src-tauri/src/lib.rs` 注册受限认证命令，新增 HTTP adapter、会话 runtime 和系统凭据存储适配；维护 Cargo.lock。
- 使用 Rust HTTP 客户端和跨平台系统凭据库；按需缩小 Tauri 命令访问范围，前端不获得通用 HTTP 或凭据读取权限。
- 外部依赖 `https://token-matrix.com`；说明文档未验证线上部署，契约缺失必须明确报告，不以演示结果替代真实认证。
