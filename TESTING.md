# 测试规则

## 桌面端 CI

PR、推送到 `main` 和手动运行「桌面端 CI/CD」会在 Windows 上运行 `npm ci`、`npm run build`、`npm test`、Playwright 和 Rust 单元测试。同一 PR 再次提交会取消旧运行。

套件安装回归覆盖两段流程：

- `npm run test:e2e -- suite.spec.ts` 使用模拟 Tauri 响应，验证套件组件、安装进度、按 Agent 导入 CC Switch 配置、连接验证和 Orca 启动按钮。
- 先运行 `npm run pi:prepare`，再运行 `cargo test --locked --manifest-path src-tauri/Cargo.toml --lib setup::suite::tests::bundled_pi_reports_component_activity_and_receipt -- --ignored --exact`。此测试用随包 Pi 和回环网关验证 Orca Skill 的读取、模型切换、重试、脱敏事件与夹具回执。

线上验收仅由 `workflow_dispatch` 的 `live=true` 触发。远程 Skill 更新前保持默认关闭。准备好后，将测试 Key 存为仓库 Actions Secret `TOKEN_MATRIX_E2E_KEY`，在「桌面端 CI/CD」选择分支、平台并勾选线上验收。也可运行 `gh workflow run desktop.yml --ref <分支> -f live=true -f platform=windows`。可选平台为 `windows`、`macos`、`linux` 和 `all`。普通 PR、push 和默认手动任务只使用夹具。

线上任务在全新的托管运行机上安装含 WebView 驱动的应用，使用真实目录和模型，安装 CC Switch、Orca 及 Key 匹配的 Agent，逐项确认供应商导入，核对助手的真实 CLI 探针回执和 Orca 窗口。至少需要一个匹配的 Agent 和可执行安装 Skill 的模型权限。当前套件执行随包 Skill；启动套件前，线上任务会读取授权渠道已发布的 Agent Skill，逐一核对其正文与本提交一致；服务端可以替换发布清单中制品的版本、最低版本、下载地址和摘要，其余内容须相同。

## 标签发布

发布前在同一提交手动选择 `live=true`、`platform=all`、`require_all=true`。三个平台都必须使用可覆盖全部三个 Agent 的 Key 通过完整验收。随后推送匹配版本的标签，或在「发布桌面安装包」选择 `main` 并输入已有标签。

## 按改动选择测试

- 改动影响功能模块时，运行覆盖受影响行为的测试。如果其他模块依赖该行为，也要运行对应的集成测试。
- 仅修改文档、注释或排版，且不影响功能行为时，跳过功能测试。
- 仅在必要时运行全量测试，例如共享逻辑的影响范围难以界定，或按模块测试不足以验证跨模块回归风险时。

更改套件安装执行链路时，运行上述 Pi 回环夹具和相关界面测试。常规 Rust 套件使用 `cargo test --locked --manifest-path src-tauri/Cargo.toml --lib`。`repair_local_claude_terminal` 是显式手动修复命令，执行它会操作本机终端配置。

运行 `npm test` 检查发布清单、Skill 探针契约和 Windows 用户注册表的覆盖及还原。显式设置 `AGENT_INIT_TEST_AGY_BINARY`、`AGENT_INIT_TEST_CLAUDE_PROBE`、`AGENT_INIT_TEST_CODEX_PROBE` 为已核实来源的本机客户端绝对路径，可在隔离目录向回环网关执行三个真实探针。
