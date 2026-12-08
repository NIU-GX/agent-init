# 测试规则

## Orca 安装流程

`npm run test:e2e -- suite.spec.ts` 验证组件计划、Pi 活动、迟到快照、失败重试与 Orca 启动按钮。`cargo test --locked --manifest-path src-tauri/Cargo.toml --lib setup::suite:: -- --include-ignored` 使用随包 Pi 和本地模型夹具读取 Orca 安装 Skill、执行命令并核对脱敏事件。先运行 `npm run pi:prepare`。

真实安装验收需在干净的设备或虚拟机输入测试 Key，在 CC Switch 确认每个供应商，从 Orca 新开终端运行已匹配的 Agent 并取得预期网关的回复。下面的历史桌面脚本仍使用单平台向导及旧 Skill 的配置合同，不能用于验收新入口。

## GitHub Actions 桌面全流程

### 日常验证

PR 和推送到 `main` 会在 Windows 上运行 `npm ci`、`npm run build`、`npm test`、`npm run test:e2e -- --workers=2` 和 `cargo test --locked --manifest-path src-tauri/Cargo.toml --lib`。开发时可在本机按下方测试规则选择受影响的用例。同一 PR 再次提交会取消旧运行。

### 本机 Windows 安装与调用

在 Windows x64 上启用 Windows 沙盒并完成系统要求的重启。宿主机使用项目的 npm、Rust、Tauri 构建环境和 Python 3。在仓库目录运行 `npm run test:installed -- claude`，也可把客户端换成 `antigravity` 或 `codex`。每次运行只验收一个客户端，构建启用 `desktop-e2e` 的 NSIS 包，打开全新沙盒、静默安装并在真实 WebView 执行安装流程。CLI 从新终端请求随机口令，Codex Desktop 使用 Microsoft Store 渠道，核对包内运行时回复和主窗口。沙盒需要联网下载依赖和官方客户端，模型由本地测试网关响应。

命令以退出码报告结果，`desktop-diagnostics/<客户端>-*/sandbox.log` 记录沙盒安装与验收输出。宿主机只向沙盒共享只读测试材料和本次运行专用的诊断输出目录。

### 手动排查安装问题

在 Actions 的「桌面端 CI/CD」手动选择分支、平台和客户端。默认验收 Windows 上的 Codex Desktop，使用本地测试网关。可运行 `gh workflow run desktop.yml --ref <分支> -f platform=windows -f agent=codex`。两个选择都设为 `all` 可验收全部八项。Linux 支持 Claude Code 和 Antigravity。工作流先验证所选组合，再运行基础检查，并为每个选中的平台构建一个测试包。

需要联调线上服务时，在仓库 Secrets 中配置具备模型目录、Pi 和所选客户端目标模型权限的 `TOKEN_MATRIX_E2E_KEY`，并勾选真实 Key 或传 `-f live=true`。Codex 的线上目录也必须提供桌面安装目标，验收会检查安装记录、同包运行时探针和可见主窗口。每项线上验收消耗模型额度，使用公网 DNS 和正常 HTTPS 信任链。线上模式先用该 Key 读取模型目录，再为目录中支持所选工具的渠道打包和验收。缺少的渠道列在 Actions 摘要中并跳过；全部缺少时只运行基础检查。目录请求失败、已选渠道的安装或调用失败仍会使 CI 失败。线上模式不上传诊断文件。

### 标签发布与安装验收

推送匹配桌面版本的 `v*` 标签后，工作流构建三个原生测试包和六个正式包。每个受支持的客户端与系统组合使用独立的临时运行机，安装 NSIS、DMG 或 DEB，在真实 WebView 输入测试 Key、选择客户端并点击「开始安装」。八项本地网关回归全部通过后才发布。Actions 安装包和失败诊断保留三天，正式包可从 GitHub Releases 下载。

| 客户端 | 验收平台 | 通过条件 |
| --- | --- | --- |
| Codex Desktop | Windows x64、macOS ARM64 | 从 Microsoft Store 或 Homebrew 安装清单指定的桌面应用，核验包身份和版本，用同一桌面包的运行时完成 Responses 请求。点击「开始使用」后，操作系统必须能找到该 GUI 程序的可见窗口。 |
| Claude Code CLI | Windows x64、macOS ARM64、Ubuntu x64 | 界面显示「准备就绪」，从新 shell 调用 `claude -p`，通过 Anthropic Messages 鉴权并返回本次随机口令。 |
| Antigravity CLI | Windows x64、macOS ARM64、Ubuntu x64 | 界面显示「准备就绪」，新 shell 读取安装器写入的用户环境，调用 `agy -p` 并取得 Gemini 原生接口返回的本次随机口令。 |

Codex Desktop 的开发清单目前只提供 Windows 和 macOS 目标。Windows 任务使用带 WinGet 的 Windows Server 2025 runner。商店安装失败或渠道版本与清单不符会导致该项失败，可在 `codex-install.log` 查看渠道输出。

本地 HTTPS 网关提供测试 Key 对应的模型目录、Pi 工具调用回复和客户端协议回复。测试网关从仓库读取单文件 Skill，通过发布版使用的 HTTPS 接口返回其完整 Markdown。CLI 制品从清单中的地址下载并校验。八项验收独立报告结果，失败时可从 Actions 的 `desktop-diagnostics` 制品查看界面状态、截图和日志。测试包启用 `desktop-e2e` Cargo feature 以信任一次性测试证书并操作 WebView。发布标签仍会构建六个标准安装包，全部八项通过后才发布。

需要联调三个线上 Skill 接口时，先在桌面端连接有对应权限的 API Key，设置 `AGENT_INIT_LIVE_SETUP=1`，运行 `cargo test --locked --manifest-path src-tauri/Cargo.toml --lib setup::catalog::remote::tests::live_setup_with_saved_connection -- --ignored --exact --nocapture`。该测试只读取清单并验证本机的目标选择。

- 改动影响功能模块时，运行覆盖受影响行为的测试。如果其他模块依赖该行为，也要运行对应的集成测试。
- 仅修改文档、注释或排版，且不影响功能行为时，跳过功能测试。
- 仅在必要时运行全量测试，例如共享逻辑的影响范围难以界定，或按模块测试不足以验证跨模块回归风险时。

更改安装执行链路时，运行 `npm run pi:prepare` 和 `cargo test --locked --manifest-path src-tauri/Cargo.toml --lib setup:: -- --include-ignored`。隔离网关提供 Pi 工具调用，验证读取 Skill、配置、客户端真实进程回执和拒绝无效回执。常规 Rust 套件使用 `cargo test --locked --manifest-path src-tauri/Cargo.toml --lib`。`repair_local_claude_terminal` 是显式手动修复命令，执行它会操作本机终端配置。

运行 `npm test` 检查发布清单、Skill 探针契约和 Windows 用户注册表的覆盖及还原。显式设置 `AGENT_INIT_TEST_AGY_BINARY`、`AGENT_INIT_TEST_CLAUDE_PROBE`、`AGENT_INIT_TEST_CODEX_PROBE` 为已核实来源的本机客户端绝对路径，可在隔离目录向回环网关执行三个真实探针。沙盒桌面测试单独检查从 UI 到新终端的链路；其中 Pi 模型回执来自测试网关。正式分发还需要验证线上接口交付的 Skill 版本及真实模型联调。
