# agent-init

轻量级跨平台桌面工具，基于 Tauri 2、Vue 3 和 TypeScript。桌面客户端根据 Token Matrix API Key 准备 CC Switch、Orca 和授权的 Agent。

## 技术栈

- Tauri 2：桌面运行时与系统能力，Rust 后端。
- Vue 3 + TypeScript：界面与交互。
- Vite：前端开发与构建。
- npm：依赖管理，提交 package-lock.json 和 src-tauri/Cargo.lock。
- OpenSpec：需求、设计、任务与变更归档。

面向 Windows、macOS、Linux；各平台分别构建和验证。暂不引入路由、状态管理库或 UI 组件库，按业务需要添加。

## 环境准备

- Node.js >= 22.20.0，npm。
- Rust stable 工具链。
- Windows：Visual Studio C++ Build Tools（MSVC 与 Windows SDK）及 WebView2。
- macOS：Xcode Command Line Tools。
- Linux：按发行版安装 Tauri 所需的 WebKitGTK 等系统依赖。
- 安装助手的账号密钥存储：Windows 使用 Credential Manager，macOS 使用 Keychain；Linux 使用 Secret Service，需可用的用户 D-Bus 会话与密钥环服务，并安装 libdbus 开发依赖（Debian/Ubuntu：`libdbus-1-dev`、`pkg-config`）。存储不可用时不降级保存明文凭据。
- 完整系统依赖说明：https://v2.tauri.app/start/prerequisites/

## 开发

```sh
npm ci
npm run tauri dev
```

`npm run dev` 只启动前端，真实密钥校验需要在桌面窗口中运行。

## 验证与打包

```sh
npm run build
cargo check --manifest-path src-tauri/Cargo.toml
npm run tauri build
```

桌面安装包默认生成于 `src-tauri/target/release/bundle/`。
当前应用名为 Token Matrix，标识为 com.agentinit.app。

### GitHub Actions 打包与发布

提交 PR、推送到 `main` 或手动运行「桌面端 CI/CD」时，GitHub Actions 在 Windows 上运行构建、Node、Playwright、Rust 和套件安装夹具测试。同一 PR 的新运行会取消旧运行。远程 Skill 更新前暂停真实安装验收，详见[测试规则](./TESTING.md)。通过发布验收后会构建以下六个正式安装包。

| 系统 | 架构 | 安装包 |
| --- | --- | --- |
| Windows | x64、ARM64 | NSIS 安装程序（`.exe`） |
| macOS | Intel、Apple Silicon | 磁盘映像（`.dmg`） |
| Linux | x64、ARM64 | Debian 包（`.deb`，在 Ubuntu 24.04 上构建） |

安装助手运行时从 Token Matrix 获取 Skill，手动验收和标签发布均无需配置 Skill 地址、公钥或签名。工作流未配置 Windows 代码签名或 Apple 开发者签名与公证，系统可能显示发布者提示。macOS 包使用 ad-hoc 签名（`bundle.macOS.signingIdentity` 为 `-`），保证整个应用的签名完整：否则从浏览器下载后会被提示「已损坏」，而不是可以在「隐私与安全性」里放行的「无法验证开发者」。

将项目推送到 GitHub 后，给待发布的提交打标签并推送。标签为 `v` 加上 `src-tauri/tauri.conf.json` 中的版本号。例如，发布 0.1.0 时：

```sh
git tag v0.1.0
git push origin v0.1.0
```

独立的「发布桌面安装包」可由版本标签触发，也可在 Actions 选择 `main` 并输入已有标签手动运行。远程 Agent Skill 更新后，在「桌面端 CI/CD」勾选线上验收即可使用 `TOKEN_MATRIX_E2E_KEY` 验证授权组件。发布需要同一提交在全部三个平台通过完整套件验收，具体参数见[测试规则](./TESTING.md)。需要先拿到安装包内测时，可在 Actions 手动运行「内测安装包」，六个平台的包保存在该次运行的产物中（保留 14 天），不打标签也不发布。

## OpenSpec 工作流

仅当用户明确要求使用 spec（OpenSpec）时才启用以下流程。OpenSpec 已作为项目开发依赖安装，可通过 `npm run openspec -- <命令>` 使用。

1. 明确需求：使用 Codex 的 `$openspec-explore`。
2. 创建变更：使用 `$openspec-propose <变更名称>`，生成 proposal、design、specs、tasks。
3. 明确范围后使用 `$openspec-apply-change` 实现并验证。
4. 完成后使用 `$openspec-archive-change` 归档并同步正式规格。

```sh
npm run openspec -- list
npm run openspec -- validate --all --strict
```

`openspec/specs/` 保存当前规格；`openspec/changes/` 保存进行中的变更及归档。
`openspec/config.yaml` 记录技术栈和项目约定，`.agents/skills/` 保存 Codex 工作流。
新会话若未自动发现技能，可以直接让 Codex 读取对应 SKILL.md。

## 依赖维护

package.json 中通过 overrides 将 OpenSpec 的间接依赖 cross-spawn 固定为 7.1.2、tar 固定为 8.0.5，以修复 npm audit 报告。升级 OpenSpec 时重新检查是否还需要这些覆盖配置。

## 安装向导

输入 Token Matrix API Key 并验证后，安装页按模型目录的 `family` 和 `tools` 生成计划。支持 Codex CLI、Claude Code 和 Antigravity CLI（`agy`）。点击「开始安装」后，随包 Pi 使用授权 GPT，依次运行 `skills/` 下对应的安装 Skill，核验并复用已有程序。CC Switch 和 Orca 的安装 Skill 随宿主打包。页面展示当前动作、已就绪数、执行时间和最近 120 条活动。诊断日志记录工具、关联任务、耗时和错误类别。

首次配置时，助手把供应商链接交给已安装的 CC Switch。请确认导入并启用 Token Matrix，然后回到助手点击「已确认，验证」。助手核对活动配置，并通过实际客户端请求随机口令。已交付的导入请求会被记录，重试或重启后可继续验证；如果取消了导入，可以手动重新打开导入窗口。之后通过「管理配置」在 CC Switch 修改 Key、模型、供应商及备份。

至少一个 Agent 验证通过且 Orca 已就绪时，可点击「打开 Orca」。在 Orca 的 Agent 选择器中启动对应工具。其他失败项可以单独重试。历史安装的密钥或环境变量若覆盖 CC Switch 的配置，需要在本机检查原设置。

### 一键导入

安装后，系统会把 `tokenmatrix://` 链接交给安装助手。网页上的 `tokenmatrix://connect?key=<URL 编码的 API Key>` 链接会打开助手并带入这把 Key：未连接时直接验证并连接；已连接时先确认是否替换，取消则保持原连接。验证失败时停在密钥页并显示原因，原密钥保留。其他 `tokenmatrix://` 链接和格式不对的 Key 会被忽略。助手已在运行时，Windows 和 Linux 上再次打开链接会交给现有窗口（单实例），不会再开一个。链接只在本机传递，不会把 Key 发到网络上。

### 安装日志与问题反馈

发布版和开发版都会在应用数据目录写入 `logs/setup.log`。Windows 默认位置为 `%APPDATA%\com.agentinit.app\logs`。单份日志上限为 128 KiB，上一份为 `setup.previous.log`。开发版也向启动终端输出日志。

在安装助手任意页面点击 **问题反馈**。展开 **查看本机日志位置** 可复制文件路径。可多选问题类型并填写问题描述，点击 **发送反馈** 后把收到的编号提供给支持人员。持续安装十分钟时页面会提示反馈。发送反馈自动使用向导当前连接的密钥。网络或鉴权故障时也可手动发送本机日志文件。

诊断报告包含系统类型和 CPU 架构、应用版本、所选平台、任务阶段、模型名称和本次运行最近最多 1024 条脱敏日志。日志按 JSON 编码后的 192 KiB 预算优先保留最新完整记录。发送前会说明采集范围，报告由用户手动提交。联调时可查阅[反馈接口文档](server/feedback-api.md)与[接收端部署说明](server/README.md)。

按报告中的 `task.id` 查找安装记录。`skill.tool` 用调用序号关联工具开始与结束，记录耗时、工具报错状态和可用的命令退出码。`skill.finish` 记录整次尝试的耗时和结果。

模型列表和 Skill 下载的 HTTP 日志使用请求编号关联。出现“未收到响应头”时，可查看该请求是否已观测到新连接就绪。“读取响应体失败”会同时给出 HTTP 状态、已读字节和读体耗时。底层返回的 DNS、TLS 和系统 I/O 错误会记录为脱敏类别。单独一次建连超时可能无法再细分。

- `npm run build` 检查正式前端。
- `npm run test:e2e -- setup.spec.ts skills-preview.spec.ts` 验证向导和本地 Skill 模拟器。
- `cargo test --manifest-path src-tauri/Cargo.toml` 与 `cargo check --manifest-path src-tauri/Cargo.toml` 验证宿主。自动测试使用夹具。
