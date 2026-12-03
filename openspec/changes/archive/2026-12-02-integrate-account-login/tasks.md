## 1. 契约与依赖

- [x] 1.1 从服务端契约或说明引用的 authority_contract.rs 确认密码及 MFA capability 键，保存脱敏 authority/settings/登录响应 fixture；验证缺少映射时功能不可用，未知能力不启用功能。
- [x] 1.2 添加 reqwest/rustls 与 keyring 平台后端并维护 Cargo.lock；通过 cargo check 验证当前平台依赖可用，记录其他平台依赖要求。

## 2. Rust 认证能力

- [x] 2.1 实现固定 Origin、禁用重定向、超时、1 MiB 上限及分层 envelope 校验；通过 mock transport 验证路径、方法、请求头、无错误 Bearer 注入及非法响应拒绝。
- [x] 2.2 实现公共设置、authority allowlist 与 captcha 能力限制；测试缺失 guarantee、未知版本和验证码开启时不发送密码登录。
- [x] 2.3 实现密码登录、MFA challenge、六位 TOTP 验证及 me 查询，激活前校验完整 pair；测试错误密码、MFA 成功/失败/取消、缺 token/TTL 和 me 失败均不产生错误在线态。
- [x] 2.4 实现本应用隔离的系统凭据存储与会话投影；用 fake vault 测试写入/删除失败，检查 IPC 与日志无 token，并在 Windows 实测存取删除。
- [x] 2.5 实现启动恢复、过期前按需刷新及共享在途任务；通过并发测试验证只发送一次 refresh、轮换保存、短 TTL 无循环、过期和撤销清理及网络故障不自动重放。
- [x] 2.6 实现 generation 校验、串行凭据提交和本地优先退出；通过竞态测试验证退出后迟到结果不能恢复会话，普通 logout 成功始终显示远端未确认，删除失败可重试且不误报完成。
- [x] 2.7 实现结构化错误和 429 Retry-After 退避；测试 reason 映射、数字及无效等待值、5xx 与非 JSON，确认不泄露上游原始响应。
- [ ] 2.8 注册 main 窗口专用认证 IPC 并收紧 CSP 与命令访问；验证非授权来源不能调用、前端不具备通用 HTTP 或 token 读取命令，开发和生产资源正常加载。

## 3. 前端接入

- [x] 3.1 新增类型化 auth gateway 和独立真实会话状态；测试演示标志不能恢复真实登录、模拟场景不影响真实会话、浏览器缺 IPC 不回退为成功。
- [x] 3.2 接入邮箱密码和 MFA 表单、取消及提交反馈；验证密码隐藏、秘密清空、邮箱保留、重复提交保护、验证码键盘操作及限流等待状态。
- [x] 3.3 接入 restoring、offline、expired 和退出反馈；验证本地清理失败提示、远端未确认提示，以及离线或失效不授权新操作。
- [x] 3.4 根据用户最新要求移除产品演示模式、场景开关和模拟流程，测试桩移至测试目录；验证仅真实登录可进入首页，工具操作显示暂未接入且禁用，旧演示标志不能绕过认证。

## 4. 综合验证与交付

- [x] 4.1 运行 npm test、npm run build、cargo test --manifest-path src-tauri/Cargo.toml 和 cargo check --manifest-path src-tauri/Cargo.toml，修复相关失败并记录结果。
- [ ] 4.2 在 Windows Tauri 窗口验证正常登录、MFA、重启恢复、网络失败和退出；有授权测试账号时完成真实联调，无账号时明确记录未完成的联调项，不用 mock 结果替代。
- [ ] 4.3 在 macOS/Linux 分别验证原生凭据存储、不可用反馈和窗口流程，记录平台结果及尚未覆盖项目，不宣称仅凭 Windows 验证已跨平台通过。
- [x] 4.4 更新 README 的真实登录、演示边界和平台依赖说明，完成 verification.md；通过 openspec validate integrate-account-login --strict，核对验收证据后再同步规格并归档。
