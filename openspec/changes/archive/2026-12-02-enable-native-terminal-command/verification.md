# 验证记录

2026-12-02，Windows。

- `npm run build` 通过。
- `npm test`：30 项通过。
- 安装相关界面测试：4 项通过，确认无需 Node.js、不再展示终端类型选择和长路径操作。
- `cargo test --manifest-path src-tauri/Cargo.toml tools::`：17 项通过、3 项显式运行测试默认忽略。新增 PATH 幂等/既有条目保留、入口注册失败保留二进制并不重新下载修复测试。
- `cargo check --manifest-path src-tauri/Cargo.toml` 通过。
- OpenSpec 严格校验通过。

真实修复仅使用 Claude。显式执行 `tools::tests::repair_local_claude_terminal`，复用已安装 2.1.334，添加其独立目录到当前用户 PATH，保留原值类型和其他条目并广播环境更新。未调用本机 Codex，未修改其程序、配置或凭据。

用机器 PATH 与更新后的用户 PATH 构造新进程环境，启动 Windows PowerShell 5.1，执行 `Get-Command claude` 及 `claude --version`：解析到应用管理目录下 Claude 原生二进制，输出 `2.1.334 (Claude Code)`。当前已打开的终端无法被外部进程自动更新环境，界面提示完全关闭终端程序后重开。

macOS/Linux 的 shell 配置适配已实现，尚未在对应平台真实验证；Windows 终端入口已完成真实验证。不包含服务登录、模型请求或终端 GUI 启动。
