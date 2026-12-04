# 安装助手的服务端 Skill

远程接口无法提供 Skill 时，桌面端优先使用该家族的本地备用客户端，再尝试模型兼容的其他本地客户端。本地按 Codex、Claude、Gemini 三个平台维护 Skill，每个目录包含一份 `SKILL.md` 和一份 `manifest.json`。开发环境使用仓库文件，发布环境使用安装包中的 `skills/`。

| Skill | 默认下载来源 |
| --- | --- |
| [Codex Desktop](setup-codex/manifest.json) | Windows 使用 Microsoft Store，macOS 使用 Homebrew cask，均支持 x64 和 arm64 |
| [Claude](setup-claude/manifest.json) | Anthropic 官方发布存储桶中的 Claude Code 2.1.334 可执行文件 |
| [Gemini](setup-gemini/manifest.json) | Antigravity CLI 使用 Google 发布的 `agy` 原生制品。Gemini CLI 使用 npm 包 `@google/gemini-cli` 0.72.0 和 Node.js 24.23.0 |

`setup-codex` 提供 Windows 和 macOS 的 Codex Desktop 安装方案。`setup-gemini` 根据模型目录中的 `tools` 选择兼容产品。两种工具均可用时，Gemini 平台优先选择 Antigravity CLI。安装日志会记录选中的客户端和 Skill 来源。

## 填写发布目标

下载主链接填写在对应平台的 `manifest.json` 的 **`targets[].artifact.urls[0]`**。选中与设备 `os` 和 `arch` 匹配的目标，在 `artifact.urls` 数组中依次填写主链接、备用链接，并将该文件的 SHA-256 填入 `artifact.sha256`。下载到电脑上的本地目录由宿主管理。

每个 `targets` 条目只绑定一个系统与架构。下面是字段示意，域名、版本、适配器和摘要均为演示值，发布前须替换为完成联调的真实记录。

```json
{
  "os": "windows",
  "arch": "x64",
  "kind": "cli",
  "product": "codex",
  "version": "0.0.1",
  "adapter": "codex-cli-responses",
  "connection": { "baseUrl": "https://token-matrix.com", "protocol": "responses" },
  "artifact": {
    "urls": ["https://download.example/codex.zip", "https://mirror.example/codex.zip"],
    "redirectOrigins": [],
    "install": { "operation": "extractExecutable", "member": "codex.exe" },
    "sha256": "0000000000000000000000000000000000000000000000000000000000000000"
  }
}
```

- `os` 支持 `windows`、`macos`、`linux`，`arch` 支持 `x64`、`arm64`。同一平台的不同系统可交付不同产品。
- `kind` 取 `cli` 或 `desktop`。一个适配器 ID 绑定该客户端及形态的安装、密钥绑定、探针和启动能力。例如 Gemini Skill 的两个客户端分别使用 `antigravity-cli-gemini` 和 `gemini-cli-generative-ai`。
- `urls` 按主、备顺序排列，共用同一 SHA-256；额外的可信 HTTPS 重定向源写入 `redirectOrigins`。如需运行时，增加 `runtimes` 数组，每项为 `id`、三段式 `version` 和相同格式的 `artifact`。
- `artifact.install` 和 `runtimes[].artifact.install` 指定制品的实际安装动作。`copyExecutable` 安装独立程序，`extractExecutable` 从归档提取 `member`，`extractPackage` 展开 npm 客户端包。镜像可以重命名下载文件，归档内部成员名由 Skill 固定。
- Pi 将本次 Key 返回的完整候选列表交给 LLM，结合目标产品和协议选择一个模型。发布者无需填写候选型号或系列。
- `connection` 描述目标客户端的 Token Matrix 网关及协议。宿主将本次选择写入任务专用的 `client-model.json`，供该 Skill 配置与验证客户端。Pi 的模型另行选取，两者共用本次 Key。

## 已有安装与原渠道升级

宿主 0.1.1 起支持 `targets[].lifecycle`。每次准备任务从本次签名清单读取目标，已开始的任务保留原来的清单。下例表示 2.1.334 至 2.1.340 可直接复用，首次安装和升级使用同一目标记录里的 `version`。省略 `lifecycle` 的历史清单使用精确版本，已有旧版本会报告缺少更新渠道。

```json
"lifecycle": {
  "minimum": "2.1.334",
  "maximum": "2.1.340",
  "channels": ["native", "npm", "managed"]
}
```

- CLI 支持官方 Claude 原生安装、三个已注册 CLI 的 npm 全局安装，以及应用管理的历史安装。npm 以原前缀和精确包版本更新。外部独立文件与发布摘要一致时可复用。遇到同名未知入口、检测失败或高于范围的版本时返回原因。
- Desktop 在对应系统选择一种渠道。Windows 的 `winget` 使用卸载注册表键、软件发布者和已签名入口；原渠道升级需要 WinGet 包标识。 `msstore` 使用商店产品 ID、包族名和软件包发布者。macOS 的 `homebrew` 使用 cask、Bundle ID 和签名 Team ID；原渠道升级需要匹配已安装 cask。Linux 的 `flatpak` 使用应用 ID 和安装范围内的 remote。系统更新器必须支持任务指定的目标版本。
- Desktop 的 `lifecycle.desktop` 提供 `package`（渠道包标识）、`application`（系统应用标识）、`publisher`（签名身份或 Flatpak remote）和 `executable`（程序名）。系统渠道提供安装和更新时可以省略 `artifact`。Skill 应核对包名、实际入口和运行目录。
- `<平台>-desktop-messages` 面向支持用户级 Claude 配置、Messages 环境变量及 `-p --output-format json` 探针的桌面程序；`<平台>-desktop-responses` 要求支持用户级 Codex 配置和 `exec --json` 探针。两者从正常用户环境打开已验证的 GUI 程序。`lifecycle.desktop.configDirectory` 指明该产品在用户主目录下实际读取的点目录（例如 `.example`），缺少普通入口配置能力时返回原因。发布者须用真实产品验证参数、配置、系统入口和模型响应。采用其他配置或探针协议的 Desktop 需要相应 Pi 扩展适配器。
- Pi 用当前用户的命令工具检测实际入口、查询包管理器并执行安装。清单格式 2 需要宿主 0.1.3 或更高版本。包含 Gemini 备用协议的发布目录需要宿主 0.1.4 或更高版本。

## 本地校验与发布

### 桌面开发

在仓库根目录运行 `npm run tauri dev`，默认直接从本目录读取平台清单和 Skill 正文。修改后刷新桌面页面即可生效。开发终端的 `[catalog.local]` 会列出实际读取的平台，以及当前设备是否匹配安装目标。要联调远程目录，在启动前同时设置发布地址与公钥文件。

### 在本地浏览器模拟

在仓库根目录运行 `npm run skills:preview`，用浏览器打开终端打印的本机地址（默认 `http://127.0.0.1:4317/`）。三个平台均可用“粘贴示例”体验。浏览器获取并校验签名目录与选定 Skill 的内容摘要，按清单中的步骤模拟安装。实际安装包下载、密钥绑定和模型调用留给桌面宿主。示例密钥不随 HTTP 请求发送。

本机服务只监听回环地址，每次启动在内存中生成测试签名密钥；改动 Skill 源后刷新页面或开始新任务即可读取更新。可通过 `SKILL_PREVIEW_PORT` 指定端口。

切换到真服务器时，设置 `SKILL_INDEX_URL` 为已发布的 HTTPS 索引地址，`SKILL_PUBLIC_KEY_FILE` 为对应的 Ed25519 公钥 PEM 路径，然后重新启动预览。索引和包若位于另一源，服务器须对本机预览源允许跨域 GET。

### 构建发布目录

从仓库根目录执行，所需 Node.js 版本沿用项目约定。

```sh
node scripts/package-skills.mjs check
node scripts/package-skills.mjs build <全新暂存目录> <索引修订号> <最低兼容桌面版本> <Ed25519私钥PEM文件>
```

输出目录的父目录须已存在。私钥由负责人保管在分发目录和仓库之外。先上传 `packages/` 中以 SHA-256 命名的不可变 JSON 包，再替换 `index.json`。增加或修改 Skill 内容时更新其三段式版本号，每次发布增加索引修订号。校验命令可以检查尚无可安装目标的 Skill 源码。

索引信封的 `payload` 和 `signature` 均采用 Base64。宿主以预置 Ed25519 公钥对解码后的原始 payload 字节验签，然后解析索引、校验修订号、清单格式与最低兼容桌面版本。包路径相对于索引，摘要按完整包字节计算。验证后将 `manifest` 和 `instructions` 分别还原为任务私有 Skill 目录的 `manifest.json` 和 UTF-8 `SKILL.md`。同一任务始终固定同一个包摘要。

未配置服务器时，安装包从应用资源目录的 `skills/` 加载构建时的清单与正文。需要独立更新 Skill 时，在打包前配置签名服务器。

## Pi 与宿主的边界

平台 Skill 包含检测、安装、升级、用户配置和故障处理步骤。Pi 通过内置 read、write、edit 以及扩展的 run_command 在本机执行。fetch_artifact 按签名清单下载，connection_files 提供配置草稿和系统凭据引用，verify_client 临时应用草稿并用普通客户端验证连接。探针失败时扩展恢复本轮配置，探针通过后交给桌面端记录已验证的启动入口。桌面端管理目录信任、Pi 进程、系统密钥库、任务快照及窗口操作。
