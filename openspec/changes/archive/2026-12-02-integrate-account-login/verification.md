# 验证记录

日期：2026-12-02。当前环境：Windows。变更按用户指令归档，未完成验证继续保留。

## 后续调整：移除产品演示模式

用户明确要求使用本人账号登录后，产品已删除演示入口、场景切换、模拟任务和模拟代理表单；历史状态机移至 tests/support，不进入产品构建。登录后工具安装和服务配置显示“暂未接入”且禁用。

调整后 `npm test` 25 项通过、`npm run test:e2e` 8 项通过、`npm run build` 通过。页面测试验证浏览器不能使用旧演示标志绕过认证，桌面表单仅有真实登录入口，密码默认隐藏，MFA 及退出流程正常。

只读请求线上 `/api/v1/settings/public` 和 `/api/v1/desktop/v1/authority`：均为 HTTP 200、code=0；authority 声明 passwordLogin=true，contractVersion=1.0.0，并提供所需三个持久会话 guarantees。未提交登录请求或用户凭据，本人账号认证结果仍由用户实际登录验证。

## 已完成

- `npm test`：25 项通过，覆盖前端 gateway、会话隔离和既有工具演示状态机。
- `npm run test:e2e`：8 项通过，使用 Edge 和模拟 Tauri IPC；覆盖 MFA 错码重试、键盘提交、取消、错误提示、秘密清空、限流、安全存储失败与演示隔离。测试数据均为非敏感 fixture，不发送真实账号密码。
- `npm run build`：类型检查及 Vite 构建通过。
- `cargo test --manifest-path src-tauri/Cargo.toml`：15 项通过，1 项原生存储测试默认忽略；覆盖 HTTP 契约、能力校验、认证、轮换、并发刷新、退出竞态及存储异常。
- `cargo test --manifest-path src-tauri/Cargo.toml native_vault_roundtrip -- --ignored`：Windows 系统凭据存取和删除测试通过，使用独立测试条目。
- `cargo check --manifest-path src-tauri/Cargo.toml`：通过。
- `npm run tauri build -- --debug --no-bundle`：成功生成嵌入生产资源的可执行文件；未生成安装包。
- `openspec validate integrate-account-login --strict`：通过。
- Tauri 前端依赖与 Rust 次版本已对齐：API 2.9.1 / tauri 2.9.5，opener 2.5.3；维护了两个锁文件，npm audit 未报告漏洞。
- Windows 开发窗口实际显示登录页，真实登录未静默回退；点击显式演示入口进入带有“交互演示 · 请勿输入真实密码”的工作台。
- 自动生成的 ACL 仅将 auth_execute 授予本地 main 窗口，命令同时检查窗口标签；IPC 使用封闭 action 枚举，无任意 URL 请求或原始 token 读取入口。已设置生产与开发 CSP。

## 未完成

- 生产资源窗口的实际显示和权限拒绝端到端检查：用户按物理 Esc 停止 computer-use，未继续进行窗口操作。因此任务 2.8 未勾选。
- Windows 原生窗口中的完整真实登录、MFA、重启恢复、网络异常和退出联调：没有提供授权测试账号；mock 与浏览器页面测试不能替代真实服务证据。任务 4.2 未勾选。
- macOS Keychain、Linux Secret Service 的原生存储和界面验证：当前只有 Windows 环境。任务 4.3 未勾选。
- 正式规格已同步并通过严格校验，归档不代表以上三项待验证工作已完成。

## 实施说明

- authority 的 passwordLogin 和 mfa 键来自本机 doge 的 authority_contract.rs，并核对 runtime_projection.rs 的必需保证；fixture 为人工构造，不含真实令牌。
- 当前进程对结果不确定的 refresh 不自动重放；保留系统凭据以支持重新启动恢复，无法保证丢失响应的轮换能恢复。安全存储删除失败时当前进程禁止自动恢复并提示重试。
- 服务只返回普通退出成功时，远端撤销始终显示未确认；不处理 CLI 设备凭据。
- 构建仍提示既有 bundle identifier `com.agentinit.app` 以 `.app` 结尾不推荐用于 macOS；本次没有更换标识，避免改变应用身份和凭据命名空间。

## 归档说明

用户明确要求归档。本次同步 account-authentication 和 account-session-ui 两份正式规格，5 份主规格严格校验全部通过。保留任务 2.8、4.2、4.3 未勾选，不将生产窗口、真实账号及跨平台验证记为通过。

## 归档补记：密码显示按钮

2026-12-02：根据用户截图反馈，在登录密码输入框中隐藏 WebView2 自带的 `::-ms-reveal` 和 `::-ms-clear` 控件，仅保留页面的“显示/隐藏”按钮，避免重复。`npm run build` 通过。本次为既有密码显示交互的样式修复，不改变认证规格；按用户“继续归档”指令补入本记录。
