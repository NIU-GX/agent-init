# agent-init

轻量级跨平台桌面工具，基于 Tauri 2、Vue 3 和 TypeScript。桌面客户端提供 Codex、Claude、Gemini 的安装向导，先选择平台，再提交 Token Matrix API Key。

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
- 密钥存储：Windows 使用 Credential Manager，macOS 使用 Keychain；Linux 使用 Secret Service，需可用的用户 D-Bus 会话与密钥环服务，并安装 libdbus 开发依赖（Debian/Ubuntu：`libdbus-1-dev`、`pkg-config`）。存储不可用时不降级保存明文凭据。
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

推送到 `main` 或提交 Pull Request 时，GitHub Actions 会构建前端，运行 Node、Playwright 和 Rust 测试。在 GitHub 的 **Actions → 桌面端 CI/CD → Run workflow** 可以手动打包。测试通过后会构建以下六个安装包，在该次运行的 **Artifacts** 中按目标架构下载。

| 系统 | 架构 | 安装包 |
| --- | --- | --- |
| Windows | x64、ARM64 | NSIS 安装程序（`.exe`） |
| macOS | Intel、Apple Silicon | 磁盘映像（`.dmg`） |
| Linux | x64、ARM64 | Debian 包（`.deb`，在 Ubuntu 24.04 上构建） |

手动打包和标签发布默认使用随包 Skill，安装向导可以直接读取平台清单。要让已安装的应用从服务器更新 Skill，先按 [Skill 发布说明](skills/README.md) 部署签名索引，再到仓库的 **Settings → Secrets and variables → Actions → Variables** 设置两个变量。

| 仓库变量 | 填写内容 |
| --- | --- |
| `SKILL_INDEX_URL` | 已部署的 `index.json` 的完整 HTTPS 地址 |
| `SKILL_PUBLIC_KEY_PEM` | 签署该索引的 Ed25519 密钥对的公钥，粘贴完整的多行 PEM |

两个变量都留空即使用随包版本。只填一项、填写变量名作为占位值或公钥格式错误会导致打包失败。工作流未配置 Windows 代码签名或 Apple 开发者签名与公证，系统可能显示发布者提示。

将项目推送到 GitHub 后，给待发布的提交打标签并推送。标签为 `v` 加上 `src-tauri/tauri.conf.json` 中的版本号。以当前版本为例：

```sh
git tag v0.1.0
git push origin v0.1.0
```

推送版本标签后，工作流会检查标签和 Skill 配置。六个包全部构建并上传成功后，同名版本会出现在 **GitHub Releases** 中。

## OpenSpec 工作流

OpenSpec 作为项目开发依赖安装，通过 `npm run openspec -- <命令>` 使用。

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

打开桌面客户端，选择平台并粘贴 Token Matrix API Key。后端从已验证的 Skill 获取当前系统的适配目标，仅向 Token Matrix 请求模型列表，检查密钥是否有权访问该平台。通过后，密钥保存在本机系统凭据库，可按平台移除。升级时尝试清理旧版本创建的本机账号凭据。

当远程 Skill 返回 404、网络暂不可用或响应无法解析时，桌面端从 `setup-codex`、`setup-claude`、`setup-gemini` 三份本地 Skill 中读取安装说明和清单。Gemini 平台的 Antigravity CLI 和 Gemini CLI 共用 `setup-gemini`，按模型声明的工具选择目标。开发时使用仓库的 `skills/`，发布时使用安装包内的同一份资源。鉴权失败、明确撤回或有效清单没有本机目标时，页面显示原因。安装日志记录选用的来源。

本机开发或打包需要启用服务器来源时，设置 `SKILL_INDEX_URL`（HTTPS 索引）和 `SKILL_PUBLIC_KEY_FILE`（发布公钥 PEM 路径），再启动或构建桌面端。服务器目录和包分别校验签名及内容摘要。详见 [Skill 发布说明](skills/README.md)。

桌面开发和打包会先运行 `npm run pi:prepare`，按系统和架构获取 Pi v1.7.0 的官方压缩包，校验固定 SHA-256 后将可执行程序及资源放入应用。构建机可用 `PI_ARCHIVE_FILE` 指定已下载的同版本压缩包。Windows、macOS、Linux 各自在目标系统构建，支持 x64 和 arm64。

随包 Pi 的启动脚本用本次提交或本机保存的 Key 请求一次 `GET https://token-matrix.com/v1/models`，优先用创建时间较新或同系列版本较高的模型启动 Pi。Pi 使用同一把 Key 发起推理，从完整列表为目标客户端优先选择最新旗舰，参考代际、版本、网关提供的创建时间及协议兼容证据。开发日志中的 `[models.pi]` 记录启动模型的调用名、协议和协议来源。`[pi.inference]` 记录每轮耗时和服务错误线索，`[pi.retry]` 记录同一启动模型的重试序号和计划延时，`[models.client]` 记录最终选中的客户端模型。三个平台均允许跨品牌选模。选模后 Pi 读取平台 Skill，直接使用命令和文件工具检测环境、安装、升级并准备用户配置。扩展从空项目目录启动实际客户端验证连接，只有收到有效模型回复才向桌面端提交已验证的入口。复用已有 Gemini CLI 时，Pi 可一次完成入口检查、配置与连接验证。原生接口明确拒绝 Key 分组时，扩展按清单尝试同一网关的备用协议，并为普通 Gemini 命令保存已验证的连接。日志中的 `[skill.tool]` 和 `[skill.probe]` 记录工具耗时与各次协议尝试。独立浏览器模拟器可通过 `npm run skills:preview` 启动。

## 验证

### 开发日志

运行 `npm run tauri dev` 时，在启动终端查看 `[catalog.config]`、`[catalog.http]`、`[skill.verify]`、`[models.http]` 等阶段。启动时会打印日志文件的实际路径，文件位于应用数据目录的 `logs/setup.log`，轮转时上一份为 `logs/setup.previous.log`。日志记录时间戳、阶段、状态码和脱敏的错误分类。发布构建和用户界面不提供此诊断日志。

模型列表和 Skill 下载的 HTTP 日志使用请求编号关联。出现“未收到响应头”时，可查看该请求是否已观测到新连接就绪。“读取响应体失败”会同时给出 HTTP 状态、已读字节和读体耗时。底层返回的 DNS、TLS 和系统 I/O 错误会记录为脱敏类别。单独一次建连超时可能无法再细分。

- `npm run build` 检查正式前端。
- `npm run test:e2e -- setup.spec.ts skills-preview.spec.ts` 验证向导和本地 Skill 模拟器。
- `cargo test --manifest-path src-tauri/Cargo.toml` 与 `cargo check --manifest-path src-tauri/Cargo.toml` 验证宿主。自动测试使用夹具。
