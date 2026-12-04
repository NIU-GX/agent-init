---
name: setup-codex
description: 按本机发布记录准备包含 Codex 的 OpenAI 桌面应用，绑定 Token Matrix 模型并用同一桌面包的运行时验证连接。
---

# 准备 Codex Desktop

本清单覆盖 Windows 和 macOS 的 x64、arm64。桌面产品当前以 ChatGPT 的名称发布，包身份沿用 Codex。目标版本、架构和产品身份见任务中的 `target`；Linux 暂无本地发布目标。

## 检测与安装

用 `setup_progress` 报告 `detect`。发现符合清单版本及身份的桌面应用时，报告 `reuse`。原渠道中存在低版本时报告 `upgrade`，缺失时报告 `install`。安装或升级完毕后重新读取应用注册和版本。来源不明、版本过高或渠道未提供目标版本时，用 `setup_failure` 返回对应原因，并保留用户的现有安装。

### Windows

当前渠道为 Microsoft Store。通过 `Get-AppxPackage -Name OpenAI.Codex` 检查当前用户的包，将包族、Publisher 和架构与清单比对。商店包版本有四段，末段为零时用前三段与清单比较。通过 `Get-AppxPackageManifest` 核实应用 `App` 的入口为包内 `app/ChatGPT.exe`，同一包内应存在 `app/resources/codex.exe`。

需要安装或升级时，从 Microsoft 产品目录读取此 Store ID 在当前市场及架构的包版本。检查 `DisplaySkuAvailabilities[].Sku.Properties.Packages` 的 `PackageFamilyName`、`Architectures` 和 `PackageFullName` 是否与目标一致。随后用当前用户的 `winget install` 或 `winget upgrade`，参数为 `--id 9PLM9XGG6VKS --exact --source msstore --accept-source-agreements --accept-package-agreements --disable-interactivity`。Store 可能随时更新，操作完成后以实际注册结果为准。

发布渠道：[Microsoft Store 产品页](https://apps.microsoft.com/detail/9plm9xgg6vks) · [Microsoft 包目录（美国市场）](https://displaycatalog.mp.microsoft.com/v7.0/products?bigIds=9PLM9XGG6VKS&market=US&languages=en-US)

### macOS

当前渠道为 `homebrew/cask/chatgpt`，本次发行支持 macOS 13 及以上版本。检测现有 ChatGPT.app，使用 Info.plist 核实应用标识、GUI 文件名及版本，通过 `codesign --verify --strict` 和 Apple 签名要求核实清单中的 Team ID。此版内置 Codex 程序的相对路径为 `Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex`。

对可复用的应用直接绑定；升级前核实原应用属于当前 Homebrew 的 `chatgpt` cask。安装或升级前通过 `brew info --json=v2 --cask homebrew/cask/chatgpt` 检查当前架构的版本和制品，源应为 `https://persistent.oaistatic.com/codex-app-prod/`，由 Homebrew 校验 cask 内的 SHA-256。用 `brew install --cask homebrew/cask/chatgpt` 安装，或用 `brew upgrade --cask --greedy homebrew/cask/chatgpt` 升级。根据实际 appdir 解析桌面应用路径。

发布渠道：[Homebrew 的 chatgpt cask 元数据](https://formulae.brew.sh/api/cask/chatgpt.json)

## 配置与验收

调用 `connection_files` 取得本次绑定模型的 TOML 草稿。顶层选择 `model_provider = "OpenAI"`，`model` 和 `review_model` 使用本次模型，设置 `web_search = "live"`、`disable_response_storage = true`、`network_access = "enabled"`。Windows 另设 `windows_wsl_setup_acknowledged = true`。

在 `[model_providers.OpenAI]` 使用 `name = "OpenAI"`、以 `/v1` 结尾的 `base_url`、以 `/v1/models` 结尾的 `model_catalog_url`、`wire_api = "responses"`、`requires_openai_auth = false`。保留 `experimental_bearer_token = "<YOUR_API_KEY>"` 占位符和 `http_headers = { "x-openai-actor-authorization" = "local-image-extension" }`。在 `[features]` 启用 `api_key_model_discovery`、`image_generation` 和 `goals`。

使用工具返回的草稿即可。验收工具把本次 Key 填入用户级 `config.toml`，合并已有字段，并维护重复配置的恢复记录。勿读取密钥或直接写用户配置。成功后新建 Codex 会话验证，原会话仍可能关联此前的 provider。

向 `verify_client` 提交上面确认的 **GUI 可执行文件绝对路径**。宿主核验桌面包的发布身份，通过同一包内的 Codex 运行时发起真实请求；收到 `ready` 后结束任务。连接或模型不兼容时按工具诊断修复、复验，保留现有用户配置。

## 发布清单

```json
{
  "schemaVersion": 2,
  "name": "setup-codex",
  "version": "3.0.0",
  "platform": "codex",
  "displayName": "Codex Desktop",
  "steps": [
    "detect",
    "download",
    "install",
    "configure",
    "verify"
  ],
  "targets": [
    {
      "os": "windows",
      "arch": "x64",
      "kind": "desktop",
      "product": "codex-desktop",
      "version": "26.1123.13983",
      "adapter": "codex-desktop-responses",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "responses"
      },
      "lifecycle": {
        "minimum": "26.1123.13983",
        "maximum": "26.1123.13983",
        "channels": [
          "msstore"
        ],
        "desktop": {
          "package": "9PLM9XGG6VKS",
          "publisher": "CN=50BDFD77-8903-4850-9FFE-6E8522F64D5B",
          "application": "OpenAI.Codex_2p2nqsd0c76g0",
          "executable": "ChatGPT.exe"
        }
      }
    },
    {
      "os": "windows",
      "arch": "arm64",
      "kind": "desktop",
      "product": "codex-desktop",
      "version": "26.1123.13983",
      "adapter": "codex-desktop-responses",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "responses"
      },
      "lifecycle": {
        "minimum": "26.1123.13983",
        "maximum": "26.1123.13983",
        "channels": [
          "msstore"
        ],
        "desktop": {
          "package": "9PLM9XGG6VKS",
          "publisher": "CN=50BDFD77-8903-4850-9FFE-6E8522F64D5B",
          "application": "OpenAI.Codex_2p2nqsd0c76g0",
          "executable": "ChatGPT.exe"
        }
      }
    },
    {
      "os": "macos",
      "arch": "x64",
      "kind": "desktop",
      "product": "codex-desktop",
      "version": "26.1123.101703",
      "adapter": "codex-desktop-responses",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "responses"
      },
      "lifecycle": {
        "minimum": "26.1123.101703",
        "maximum": "26.1123.101703",
        "channels": [
          "homebrew"
        ],
        "desktop": {
          "package": "chatgpt",
          "publisher": "2DC432GLL2",
          "application": "com.openai.codex",
          "executable": "ChatGPT"
        }
      }
    },
    {
      "os": "macos",
      "arch": "arm64",
      "kind": "desktop",
      "product": "codex-desktop",
      "version": "26.1123.101703",
      "adapter": "codex-desktop-responses",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "responses"
      },
      "lifecycle": {
        "minimum": "26.1123.101703",
        "maximum": "26.1123.101703",
        "channels": [
          "homebrew"
        ],
        "desktop": {
          "package": "chatgpt",
          "publisher": "2DC432GLL2",
          "application": "com.openai.codex",
          "executable": "ChatGPT"
        }
      }
    }
  ]
}
```
