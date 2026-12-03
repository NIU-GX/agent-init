# 测试规则

- 改动影响功能模块时，运行覆盖受影响行为的测试。如果其他模块依赖该行为，也要运行对应的集成测试。
- 仅修改文档、注释或排版，且不影响功能行为时，跳过功能测试。
- 仅在必要时运行全量测试，例如共享逻辑的影响范围难以界定，或按模块测试不足以验证跨模块回归风险时。

更改安装执行链路时，先运行 `npm run pi:prepare` 准备当前系统的 Pi，再运行 `cargo test --locked --manifest-path src-tauri/Cargo.toml --lib setup:: -- --include-ignored`。该套件通过本地网关、隔离制品和测试密钥验证真实 Pi 工具调用。设置 `AGENT_INIT_TEST_PUBLIC_GEMINI=1` 后还会在临时目录下载当前平台的 Gemini 和 Node 官方制品，校验摘要和版本，并用测试密钥在新建的空目录中向本地 Gemini 协议网关发起非交互验证。 该测试也模拟原生接口返回分组 400，检查真实 Pi 工具调用能否切换到同一网关的授权协议，并通过实际 Gemini CLI 再次验证。Pi 的模型回复由本地夹具提供。

真实网关联调可独立运行 `setup::install_test::live_gemini_with_saved_profile`（`--ignored --exact`）。显式设置 `AGENT_INIT_LIVE_GEMINI_DATA` 为桌面应用数据目录时，测试按桌面流程使用已保存的 Gemini Key、现有制品和真实模型额度；常规回归使用本地网关。
