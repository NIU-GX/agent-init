# 测试规则

## 桌面端 CI

PR、推送到 `main` 和手动运行「桌面端 CI/CD」会在 Windows 上运行 `npm ci`、`npm run build`、`npm test`、Playwright 和 Rust 单元测试。同一 PR 再次提交会取消旧运行。

套件安装回归覆盖两段流程：

- `npm run test:e2e -- suite.spec.ts` 使用模拟 Tauri 响应，验证套件组件、安装进度、按 Agent 导入 CC Switch 配置、连接验证和 Orca 启动按钮。
- 先运行 `npm run pi:prepare`，再运行 `cargo test --locked --manifest-path src-tauri/Cargo.toml --lib setup::suite::tests::bundled_pi_reports_component_activity_and_receipt -- --ignored --exact`。此测试用随包 Pi 和回环网关验证 Orca Skill 的读取、模型切换、重试、脱敏事件与夹具回执。

远程 Skill 更新前，CI 暂停真实安装验收。历史 Windows 沙盒脚本仍使用单平台向导，暂不用于现有套件。真实验收恢复后，在干净的设备或虚拟机输入测试 Key，确认 CC Switch 的供应商配置，并从 Orca 新终端运行已匹配的 Agent，核对实际网关回复。

## 标签发布

推送匹配桌面版本的标签，或在「发布桌面安装包」选择 `main` 并输入已有标签，可触发发布。发布仍需同一提交的完整安装验收记录。当前本地夹具测试不会解锁发布；验收恢复后才可发布新版本。

## 按改动选择测试

- 改动影响功能模块时，运行覆盖受影响行为的测试。如果其他模块依赖该行为，也要运行对应的集成测试。
- 仅修改文档、注释或排版，且不影响功能行为时，跳过功能测试。
- 仅在必要时运行全量测试，例如共享逻辑的影响范围难以界定，或按模块测试不足以验证跨模块回归风险时。

更改套件安装执行链路时，运行上述 Pi 回环夹具和相关界面测试。常规 Rust 套件使用 `cargo test --locked --manifest-path src-tauri/Cargo.toml --lib`。`repair_local_claude_terminal` 是显式手动修复命令，执行它会操作本机终端配置。

运行 `npm test` 检查发布清单、Skill 探针契约和 Windows 用户注册表的覆盖及还原。显式设置 `AGENT_INIT_TEST_AGY_BINARY`、`AGENT_INIT_TEST_CLAUDE_PROBE`、`AGENT_INIT_TEST_CODEX_PROBE` 为已核实来源的本机客户端绝对路径，可在隔离目录向回环网关执行三个真实探针。
