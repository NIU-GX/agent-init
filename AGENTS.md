# 项目协作约定

- 使用中文沟通和编写项目文档；代码标识符使用英文。
- 技术栈固定为 Tauri 2、Vue 3、TypeScript、Vite，使用 npm 管理依赖。
- 项目定位为轻量级桌面工具，目标平台为 Windows、macOS、Linux。
- 仅当用户明确要求使用 spec（OpenSpec）时才启用该流程。默认直接按任务要求开发和验证，新功能和架构变更也遵循此约定。
- 启用 OpenSpec 后，先读取 `openspec/config.yaml` 和 `openspec/specs/` 中的相关规格，形成 proposal、design、specs 和 tasks，范围明确后实现，验证后归档。
- 用户已明确授权的初始化工作直接完成。业务方向尚未确定，不擅自添加业务功能。
- 优先使用 Tauri 官方 API 和插件；系统权限按实际功能最小化配置。
- 前端修改运行 npm run build；Rust 修改运行 cargo check --manifest-path src-tauri/Cargo.toml。
- 按改动的影响范围选择测试，具体遵循[测试规则](./TESTING.md)。
- 更新依赖时维护 package-lock.json 和 src-tauri/Cargo.lock，禁止提交 node_modules、dist、target 或密钥。
