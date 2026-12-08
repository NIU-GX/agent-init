# agent-init

轻量级跨平台桌面工具，基于 Tauri 2、Vue 3 和 TypeScript。桌面客户端提供 Codex、Claude、Gemini 的安装向导，先连接 Token Matrix API Key，再选择授权的平台。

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

提交 PR 或推送到 `main` 时，GitHub Actions 在 Windows 上构建前端并运行 Node、Playwright 和 Rust 测试。同一 PR 的新运行会取消旧运行。手动运行「桌面端 CI/CD」可按平台和客户端排查安装问题，操作见[测试规则](./TESTING.md)。推送版本标签时会构建以下六个正式安装包。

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

独立的「发布桌面安装包」可由版本标签触发，也可在 Actions 选择 `main` 并输入已有标签手动运行。流程复用同一提交已成功的八项桌面验收，再构建六个正式包并发布 GitHub Release。发布前可用本地网关完成全部验收，无需真实模型额度。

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

首次打开桌面客户端，粘贴 Token Matrix API Key 并点击「连接并查看平台」。桌面端按模型清单的 `family` 展示平台。同一家族只显示一张卡片，副标题显示该家族 Skill 为本机选中的客户端。验证成功的 Key 保存在系统凭据库，重启会自动复验。点击「更换 API Key」可切换连接，新密钥验证失败时仍保留原密钥。旧版各平台保存的是同一把密钥时会自动复验并迁移；有多把不同密钥时需要选择其中一把重新连接。

配置 Codex 或 Claude 时，Skill 会将当前 Key 分别写入用户级 `config.toml` 的 `model_providers.OpenAI.experimental_bearer_token` 或 `settings.json` 的 `env.ANTHROPIC_AUTH_TOKEN`。配置文件及其恢复备份可能包含密钥。更换安装助手的 Key 后，在对应平台点击「开始安装」，验证成功后新建会话。

开发版与发布版共用模型目录。`GET https://token-matrix.com/v1/models` 返回模型记录，`id` 为模型标识，`family` 为平台类型，`tools` 列出该模型支持的工具。只有同时匹配所选平台和工具的文本模型才进入该客户端的候选清单。

| 平台 family | 远程安装目标 | 开发客户端 | 同域 Skill 路由 |
| --- | --- | --- | --- |
| `gpt` | Codex CLI | Codex Desktop | `GET /v1/setup/chatgpt` |
| `claude` | Claude Code | Claude Code | `GET /v1/setup/claude` |
| `gemini` | Antigravity CLI | Antigravity CLI | `GET /v1/setup/gemini` |

Skill 请求携带与模型列表相同的 `Authorization: Bearer <Key>`。接口返回 JSON 对象，`object` 为 `sub2api.setup_skill`，`platform` 对应路由末段，`data` 为 Markdown。桌面端从「发布清单」读取目标版本、安装渠道、主备下载地址和校验值，按本机系统、架构和模型权限选择目标。安装时按清单校验 SHA-256 或 SHA-512。

运行 `npm run tauri dev` 时，平台列表和安装任务直接读取仓库 `skills/setup-*/SKILL.md`。每个平台的安装说明和 JSON 发布清单都在同一个文件中。运行 `npm run tauri build` 生成的应用只从上表的 HTTPS 接口取得 Skill，安装包省去本地 Skill。远程获取失败时，界面显示对应原因，可重试。Gemini 平台只选择 Antigravity CLI。本机试用构建可运行 `npm run tauri -- build --debug --no-bundle --features local-skills`，该构建直接读取此工作区的 Skill。安装日志中的 `skill.source` 记录所用来源。

桌面开发和打包会先运行 `npm run pi:prepare`，按系统和架构获取 Pi v1.7.0 的官方压缩包，校验固定 SHA-256 后将可执行程序及资源放入应用。构建机可用 `PI_ARCHIVE_FILE` 指定已下载的同版本压缩包。Windows、macOS、Linux 各自在目标系统构建，支持 x64 和 arm64。

随包 Pi 的启动脚本用本次提交或本机保存的 Key 请求 `GET https://token-matrix.com/v1/models`，优先用创建时间较新或同系列版本较高的 GPT 文本模型启动 Pi。Pi 使用同一把 Key 发起推理，从匹配所选平台和工具的候选中优先选择最新旗舰，参考代际、版本、网关提供的创建时间及协议兼容证据。诊断日志中的 `[models.pi]` 记录启动模型的调用名、协议和协议来源。`[pi.inference]` 记录每轮耗时和服务错误线索，`[pi.retry]` 记录同一启动模型的重试序号和计划延时，`[models.client]` 记录最终选中的客户端模型。所有 Pi 启动和重试候选都必须是 GPT。选模后 Pi 读取平台 Skill，直接使用命令和文件工具检测环境、安装、升级并准备用户配置。Pi 按 Skill 直接运行客户端，以实际进程返回的挑战验收，保存经核验的启动入口和离线恢复步骤。独立浏览器模拟器可通过 `npm run skills:preview` 启动。

安装验证通过后，再次打开助手会直接进入已安装客户端的操作页。有多个已安装客户端时，先在平台目录选择客户端。点击「开始使用」由本机直接打开客户端。

「还原原配置」使用本机备份恢复该客户端最近一次成功安装前的连接配置，随后清除该客户端的助手密钥和安装记录。备份校验失败或受管字段发生冲突时，助手会提示核对配置。旧版安装沿用当时保存的备份，连续配置后可能只保留首次接管前的原值。

### 一键导入

安装后，系统会把 `tokenmatrix://` 链接交给安装助手。网页上的 `tokenmatrix://connect?key=<URL 编码的 API Key>` 链接会打开助手并带入这把 Key：未连接时直接验证并连接；已连接时先确认是否替换，取消则保持原连接。验证失败时停在密钥页并显示原因，原密钥保留。其他 `tokenmatrix://` 链接和格式不对的 Key 会被忽略。助手已在运行时，Windows 和 Linux 上再次打开链接会交给现有窗口（单实例），不会再开一个。链接只在本机传递，不会把 Key 发到网络上。

## 验证

Antigravity CLI 使用 Gemini API Key 模式。安装 Skill 在 `~/.gemini/antigravity-cli/settings.json` 设置 `modelProvider` 为 `gemini`，用 `GOOGLE_GEMINI_BASE_URL` 和 `GEMINI_API_KEY` 提供 Token Matrix 连接。Windows 将两项值写入用户环境，macOS 和 Linux 由当前 shell 的启动文件从权限为 `0600` 的文件读取。验证模型回复后迁移旧启动脚本。「开始使用」在新终端执行 `agy`，沿用客户端当前选择的模型。需要临时指定模型时，可在终端运行 `agy --model gemini-api://<模型调用名>`。[配置方式参考](https://docs.aicentos.com/clients/antigravity-cli)

### 安装日志与问题反馈

发布版和开发版都会在应用数据目录写入 `logs/setup.log`。Windows 默认位置为 `%APPDATA%\com.agentinit.app\logs`。单份日志上限为 128 KiB，上一份为 `setup.previous.log`。开发版也向启动终端输出日志。

在安装助手任意页面点击 **问题反馈**。展开 **查看本机日志位置** 可复制文件路径。可多选问题类型并填写问题描述，点击 **发送反馈** 后把收到的编号提供给支持人员。持续安装十分钟时页面会提示反馈。发送反馈自动使用向导当前连接的密钥。网络或鉴权故障时也可手动发送本机日志文件。

诊断报告包含系统类型和 CPU 架构、应用版本、所选平台、任务阶段、模型名称和本次运行最近最多 1024 条脱敏日志。日志按 JSON 编码后的 192 KiB 预算优先保留最新完整记录。发送前会说明采集范围，报告由用户手动提交。联调时可查阅[反馈接口文档](server/feedback-api.md)与[接收端部署说明](server/README.md)。

按报告中的 `task.id` 查找安装记录。`skill.tool` 用调用序号关联工具开始与结束，记录耗时、工具报错状态和可用的命令退出码。`skill.finish` 记录整次尝试的耗时和结果。

模型列表和 Skill 下载的 HTTP 日志使用请求编号关联。出现“未收到响应头”时，可查看该请求是否已观测到新连接就绪。“读取响应体失败”会同时给出 HTTP 状态、已读字节和读体耗时。底层返回的 DNS、TLS 和系统 I/O 错误会记录为脱敏类别。单独一次建连超时可能无法再细分。

- `npm run build` 检查正式前端。
- `npm run test:e2e -- setup.spec.ts skills-preview.spec.ts` 验证向导和本地 Skill 模拟器。
- `cargo test --manifest-path src-tauri/Cargo.toml` 与 `cargo check --manifest-path src-tauri/Cargo.toml` 验证宿主。自动测试使用夹具。
