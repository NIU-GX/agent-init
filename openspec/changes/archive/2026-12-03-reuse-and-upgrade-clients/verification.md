# 验证记录

在 Windows x64 完成前端构建、Cargo 检查和本地回归。测试使用临时前缀、临时安装目录、测试凭据与回环网关。

| 验证 | 结果 |
| --- | --- |
| `node scripts/package-skills.mjs check` | 三个 Skill，各六个系统与架构目标 |
| `npm test` | 4 项通过，覆盖新旧清单、渠道、版本范围与签名发布 |
| `npm run build` | TypeScript 与 Vite 构建通过 |
| `npm run test:e2e -- setup.spec.ts skills-preview.spec.ts --workers=1` | 17 项通过，包含升级提示、占用错误和重试 |
| `cargo check --locked --manifest-path src-tauri/Cargo.toml` | 通过 |
| `npm run pi:prepare` | Windows x64 Pi 1.7.0 已准备 |
| `cargo test --locked --manifest-path src-tauri/Cargo.toml --lib setup:: -- --include-ignored --test-threads=2` | 25 项通过，包括真实 Pi RPC 与本地网关回归 |
| `openspec validate reuse-and-upgrade-clients --strict` | 通过 |

隔离用例覆盖 npm 原前缀升级、升级重试、入口缺失与遮蔽、超范围版本、首次安装前复检，以及按 WinGet、Microsoft Store、Homebrew 和 Flatpak 身份选择 Desktop。桌面夹具通过同一程序完成非交互模型探针并启动到指定档案。macOS、Linux 系统查询和各渠道更新器由替身提供；新增具体 Desktop 产品时仍需在对应系统对真实更新器、密钥配置和模型连接做发布验收。

本次未启用访问公共 Gemini 制品或真实付费网关的可选测试，未运行本机已有客户端的安装或升级。
