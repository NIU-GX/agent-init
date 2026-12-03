## Why

用户已有 Token Matrix API Key，现有桌面端仍要求邮箱、密码及可能的 MFA。工具安装通过版本检查后就结束，用户仍需自己把密钥和模型服务接入 CLI。

## What Changes

- 用户提交一次 Key，内置 Pi 和所选客户端从同一份授权清单分别选模。宿主优先用较新的模型启动 Pi。Pi 通过真实模型请求，从完整清单中为所选客户端自主选模，Skill 提供目标产品及协议。

- 开发构建在终端和本机文件记录安装助手实际阶段、Pi 启动模型与协议选择依据、各次推理结果和自动重试，用户界面无日志入口。
- 桌面开发默认读取仓库中的 Skill 源文件，发布时切换到负责人维护的签名索引。

- **BREAKING** 首屏从服务器发布并在本机校验的 Skill 目录展示 Codex、Claude、Gemini。点击平台后粘贴 Token Matrix API Key，点击“开始安装”同时提交密钥并授权所选目标。
- 所选目标的密钥验证通过后，桌面端启动随包分发的现成 Agent（暂定 Pi Coding Agent），由它读取对应 Skill，完成环境检测、下载或复用、凭据绑定、服务验证和可点击的启动入口。
- **BREAKING** 首版通过应用管理的启动入口加载所选服务，取代原规格中默认接管全局 CLI 配置和切换全局服务档案的设计。
- 发布负责人在自己的服务器上发布版本化 Skill，按平台、操作系统和架构指定交付 CLI 或桌面程序、准确的应用标识及稳定下载链接，可登记同一制品的备用链接。终端用户只选品牌，Pi 执行已验证的 Skill。负责人可独立更新 Skill；安装助手仅展示用户向导。
- 首版适配 Codex、Claude、Gemini 三个入口。客户端与下载、密钥配置和验证方式由各自 Skill 管理。其他厂商密钥、账号管理与自行输入网关地址均在本次范围之外。

## Capabilities

### New Capabilities

- `setup-agent` 内置 Agent、服务端 Skill 发布、自动更新和本机缓存、受限宿主操作及无人值守故障恢复。

### Modified Capabilities

- `account-authentication` 用 API Key 与模型清单替换密码、MFA 和刷新令牌。
- `account-session-ui` 为选中的平台输入密钥、恢复连接、更换和移除本机密钥。
- `agent-workspace-ui` 先选平台，在密钥页提交一次，验证后点击使用。
- `service-profile-ui` 应用管理的每工具连接和凭据绑定，保留已有 CLI 设置。
- `tool-installation` 单次授权覆盖安装到验证，区分安装和端到端就绪。

## Impact

主要影响 Vue 的 App、ToolPanel、认证与任务 IPC，以及 Rust 的 account、tools 和终端启动。复用已存在的系统凭据库、制品校验下载器，新增维护者指定来源的解析能力。首版同时面向 Windows、macOS、Linux。Tauri 按系统和架构打包 Pi，通过后台子进程接入；三个系统均须完成三种平台入口的端到端验收，再确认选型。只在实施时变更代码、依赖、README 与测试。

## 安装决策

由 Pi 根据发布目标和实际机器状态选择安装与恢复动作，错误调用可在同一次安装内修正。

## 验证失败处理

安装故障先交给 Pi 自主检查并尝试受支持的修复路径。Gemini 原生协议受限时，允许保留同一客户端并使用本次 Key 的其他已授权协议。
