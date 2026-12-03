# 安装助手的服务端 Skill

每个目录内的 `SKILL.md` 是 Pi 的入口，`manifest.json` 指定默认下载地址。三个 Skill 均提供 Windows、macOS、Linux 的 x64 和 arm64 条目。

| Skill | 默认下载来源 |
| --- | --- |
| [Codex](setup-codex/manifest.json) | OpenAI 官方 GitHub Release 中的 Codex CLI 0.173.0 原生归档 |
| [Claude](setup-claude/manifest.json) | Anthropic 官方发布存储桶中的 Claude Code 2.1.334 可执行文件 |
| [Gemini](setup-gemini/manifest.json) | Google 在 npm 发布的 `@google/gemini-cli` 0.72.0，各系统共用同一个包，配套 Node.js 24.23.0 从 nodejs.org 按系统和架构获取 |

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
- `kind` 取 `cli` 或 `desktop`。一个适配器 ID 绑定该形态的安装、密钥绑定、探针和启动能力。其前缀为「平台标识-形态-」。宿主还须核对是否实际注册了此适配器并支持目标产品、版本和协议。
- `urls` 按主、备顺序排列，共用同一 SHA-256；额外的可信 HTTPS 重定向源写入 `redirectOrigins`。如需运行时，增加 `runtimes` 数组，每项为 `id`、三段式 `version` 和相同格式的 `artifact`。
- `artifact.install` 和 `runtimes[].artifact.install` 指定制品的实际安装动作。`copyExecutable` 安装独立程序，`extractExecutable` 从归档提取 `member`，`extractPackage` 展开 npm 客户端包。镜像可以重命名下载文件，归档内部成员名由 Skill 固定。
- Pi 将本次 Key 返回的完整候选列表交给 LLM，结合目标产品和协议选择一个模型。发布者无需填写候选型号或系列。
- `connection` 描述目标客户端的 Token Matrix 网关及协议。宿主将本次选择写入任务专用的 `client-model.json`，供该 Skill 配置与验证客户端。Pi 的模型另行选取，两者共用本次 Key。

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

## Pi 与宿主的边界

平台正文描述要交付的客户端、允许使用的发布目标以及实际推理验收条件。Pi 从任务私有工具读取设备状态并决定动作；扩展负责绑定任务，模型仅提交动作以及配置所需的候选编号或协议。宿主按已核实的安装、制品与配置检查前置条件。错误回执附上当前状态和可用动作，使 Pi 可以纠正并继续，正常启动和真实连接探针使用同一档案。
