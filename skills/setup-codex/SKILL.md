---
name: setup-codex
description: 检测、安装和验证 Codex CLI 的程序入口。
---

# 安装 Codex CLI

用 read 读取 setup-context.json。按本机系统和架构检测、复用或安装下列程序。用 setup_progress 报告 detect、download、install、verify，run_command 指明 purpose。每次使用临时目录暂存，核实制品来源和摘要后安装，保留未知同名程序。用户配置、凭据、备份、还原和供应商切换全部由 CC Switch 管理。禁止读取密钥，禁止编辑 Agent 配置和用户凭据。

核实装好的实际可执行文件及版本，在工作目录写 skill-result.json，包含 challenge 原值、program（原生可执行文件的绝对路径）、version 和 model（Agent 从 candidates 的 model 中选择兼容的首选旗舰，桌面组件留空）。优先找原生可执行文件；仅官方 npm JavaScript 入口使用实际 Node 绝对路径作为 program，另加 script 字段为包内入口绝对路径。请保证普通终端和 Orca 都能通过 PATH 找到 Agent。无法完成时用 setup_failure 提交具体错误码。

从普通终端解析 codex。通过 @openai/codex 的 package.json、bin 和 npm 全局前缀验证 npm 安装。缺失时从官方 npm 注册表安装 @openai/codex，验证 npm integrity 和 codex --version。也可使用 openai/codex 的 GitHub Releases 当前架构稳定版，以该 release 提供的 SHA-256 校验后安装到用户 PATH。目标为官方 Codex CLI。优先回传已验的原生 codex 二进制，npm 包入口允许 bin/codex.js。
下方 Desktop 清单仅供旧版目录预览，当前 Orca 流程使用上面的 CLI 渠道。

## 发布清单

```json
{
  "schemaVersion": 2,
  "name": "setup-codex",
  "version": "3.0.2",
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
      "version": "26.1201.5006",
      "adapter": "codex-desktop-responses",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "responses"
      },
      "lifecycle": {
        "minimum": "26.1201.5006",
        "maximum": "26.1201.5006",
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
      "version": "26.1201.41126",
      "adapter": "codex-desktop-responses",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "responses"
      },
      "lifecycle": {
        "minimum": "26.1201.41126",
        "maximum": "26.1201.41126",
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
      "version": "26.1201.41126",
      "adapter": "codex-desktop-responses",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "responses"
      },
      "lifecycle": {
        "minimum": "26.1201.41126",
        "maximum": "26.1201.41126",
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
