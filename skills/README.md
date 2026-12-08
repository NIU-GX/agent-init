# 安装助手的 Skill

发布版安装助手使用已连接的 Token Matrix API Key 请求以下固定 HTTPS 接口。鉴权与 `GET /v1/models` 相同，使用 `Authorization: Bearer <API Key>`。

| 网关模型平台 | 开发客户端 | Skill 接口 |
| --- | --- | --- |
| `gpt` | Codex Desktop | `GET https://token-matrix.com/v1/setup/chatgpt` |
| `claude` | Claude Code CLI | `GET https://token-matrix.com/v1/setup/claude` |
| `gemini` | Antigravity CLI | `GET https://token-matrix.com/v1/setup/gemini` |

每个 `family` 对应一张平台卡片。接口返回 `{"object":"sub2api.setup_skill","platform":"…","data":"…"}`，其中 `platform` 为路由末段。`data` 中的 Markdown 包含安装说明和「发布清单」。宿主按本机系统和架构读取表中的镜像、官方备用地址及 SHA-256 或 SHA-512，并核对所选工具是否出现在该家族模型的 `tools` 中。旧版表格清单选择 Codex CLI、Claude Code 和 Antigravity CLI。新单文件清单可在受支持的系统上选择 Codex Desktop。

## 开发与发布

开发模式直接读取下表中的仓库文件。每个平台只维护一个 `SKILL.md`，正文之后的 `## 发布清单` 章节放置一个 JSON 代码块。发布包通过上表接口读取远程 Skill，可以将同一文件全文作为响应的 `data`。旧版 Markdown 表格清单继续受支持。远程服务不可用时，发布版展示错误供重试。

| 本地目录 | 产品与渠道 |
| --- | --- |
| [Codex Desktop](setup-codex/SKILL.md) | Windows 使用 Microsoft Store，macOS 使用 Homebrew cask，均支持 x64 和 arm64 |
| [Claude](setup-claude/SKILL.md) | Anthropic 官方发布存储桶中的 Claude Code 2.1.334 可执行文件 |
| [Gemini](setup-gemini/SKILL.md) | Antigravity CLI 使用 Google 发布的 `agy` 原生制品 |

`setup-codex` 提供 Windows 和 macOS 的 Codex Desktop 安装方案。`setup-gemini` 仅在模型目录的 `tools` 包含 `Antigravity CLI` 时提供该客户端。安装日志会记录选中的客户端和 Skill 来源。

清单中的 `lifecycle.minimum` 和可选的 `maximum` 决定可复用版本范围，两个端点均包含在内。仅声明下限时允许更高版本。首次安装使用 `version`。宿主按发布的正文和版本范围传递安装任务。

## 本地清单的目标字段

下载主链接填写在对应平台的 `SKILL.md` 发布清单中的 **`targets[].artifact.urls[0]`**。选中与设备 `os` 和 `arch` 匹配的目标，在 `artifact.urls` 数组中依次填写主链接、备用链接，并将该文件的 SHA-256 填入 `artifact.sha256`。下载到电脑上的本地目录由宿主管理。

每个 `targets` 条目只绑定一个系统与架构。下面是字段示意，域名、版本、适配器和摘要均为演示值，发布前须替换为完成联调的真实记录。

```json
{
  "os": "windows",
  "arch": "x64",
  "kind": "cli",
  "product": "claude-code",
  "version": "0.0.1",
  "adapter": "claude-cli-messages",
  "connection": { "baseUrl": "https://token-matrix.com", "protocol": "messages" },
  "artifact": {
    "urls": ["https://download.example/claude.exe", "https://mirror.example/claude.exe"],
    "redirectOrigins": [],
    "install": { "operation": "copyExecutable" },
    "sha256": "0000000000000000000000000000000000000000000000000000000000000000"
  }
}
```

- `os` 支持 `windows`、`macos`、`linux`，`arch` 支持 `x64`、`arm64`。同一平台的不同系统可交付不同产品。
- `kind` 取 `cli` 或 `desktop`。`adapter` 标识发布目标的客户端和形态。Antigravity CLI 使用 `antigravity-cli-gemini`。
- `urls` 按主、备顺序排列，共用同一 SHA-256；额外的可信 HTTPS 重定向源写入 `redirectOrigins`。如需运行时，增加 `runtimes` 数组，每项为 `id`、三段式 `version` 和相同格式的 `artifact`。
- `artifact.install` 和 `runtimes[].artifact.install` 指定制品的实际安装动作。`copyExecutable` 安装独立程序，`extractExecutable` 从归档提取 `member`，`extractPackage` 展开 npm 客户端包。镜像可以重命名下载文件，归档内部成员名由 Skill 固定。
- Pi 只使用当前 Key 可调用的 GPT 模型推理，从匹配所选平台的候选中选择客户端模型。发布者无需填写候选型号或系列。
- `connection` 描述目标客户端的 Token Matrix 网关及协议。宿主将本次选择写入任务专用的 `client-model.json`，供该 Skill 配置与验证客户端。Pi 的模型另行选取，两者共用本次 Key。

## 已有安装与原渠道升级

宿主 0.1.1 起支持 `targets[].lifecycle`。每次准备任务从本次清单读取目标，已开始的任务保留原来的清单。下例让 Claude Code 复用 2.1.334 及更高版本，首次安装和升级使用同一目标记录里的 `version`。省略 `lifecycle` 时按 `version` 精确匹配。

```json
"lifecycle": {
  "minimum": "2.1.334",
  "channels": ["native", "npm", "managed"]
}
```

- CLI 支持官方 Claude 原生安装、清单声明的 npm 全局安装，以及应用管理的历史安装。npm 以原前缀和精确包版本更新。原生 Claude 按已安装版本核对官方发布摘要，并用实际请求验证连接。其他配置了版本上限的客户端继续按各自的兼容范围验收。
- Desktop 在对应系统选择一种渠道。Windows 的 `winget` 使用卸载注册表键、软件发布者和已签名入口；原渠道升级需要 WinGet 包标识。 `msstore` 使用商店产品 ID、包族名和软件包发布者。macOS 的 `homebrew` 使用 cask、Bundle ID 和签名 Team ID；原渠道升级需要匹配已安装 cask。Linux 的 `flatpak` 使用应用 ID 和安装范围内的 remote。系统更新器必须支持任务指定的目标版本。
- Desktop 的 `lifecycle.desktop` 提供 `package`（渠道包标识）、`application`（系统应用标识）、`publisher`（签名身份或 Flatpak remote）和 `executable`（程序名）。系统渠道提供安装和更新时可以省略 `artifact`。Skill 应核对包名、实际入口和运行目录。
- 桌面产品的 Skill 描述配置位置、探针参数和 GUI 入口。`lifecycle.desktop.configDirectory` 指明该产品在用户主目录下读取的点目录，例如 `.example`。发布者须用真实产品验证配置、系统入口和模型响应。
- Pi 用当前用户的命令工具检测实际入口、查询包管理器并执行安装。清单格式 2 需要宿主 0.1.3 或更高版本。

## 在本地浏览器模拟

在仓库根目录运行 `npm run skills:preview`，用浏览器打开终端打印的本机地址（默认 `http://127.0.0.1:4317/`）。三个平台均可用“粘贴示例”体验。浏览器获取并校验签名目录与选定 Skill 的内容摘要，按清单中的步骤模拟安装。实际安装包下载、密钥绑定和模型调用留给桌面宿主。示例密钥不随 HTTP 请求发送。

本机服务只监听回环地址，每次启动在内存中生成测试签名密钥；改动 Skill 源后刷新页面或开始新任务即可读取更新。可通过 `SKILL_PREVIEW_PORT` 指定端口。

## Pi 与宿主的边界

平台 Skill 描述如何检测客户端、下载并核验制品、安装或升级、备份与还原配置，以及运行客户端探针。Pi 读取任务目录中的 `setup-context.json`，使用 `read`、`write`、`edit` 和 `run_command` 执行对应步骤。需要密钥的命令通过任务凭据注入环境变量。

验证时，Skill 直接运行真实客户端。桌面端核对本次挑战的探针回执与 Skill 提交的启动入口，再保存安装结果。失败后的回滚步骤由 Skill 提供。
