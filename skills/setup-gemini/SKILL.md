---
name: setup-gemini
description: 检测、安装和验证 Antigravity CLI 的程序入口。
---

# 安装 Antigravity CLI

用 read 读取 setup-context.json。按本机系统和架构检测、复用或安装下列程序。用 setup_progress 报告 detect、download、install、verify，run_command 指明 purpose。每次使用临时目录暂存，核实制品来源和摘要后安装，保留未知同名程序。用户配置、凭据、备份、还原和供应商切换全部由 CC Switch 管理。禁止读取密钥，禁止编辑 Agent 配置和用户凭据。

核实装好的实际可执行文件及版本，在工作目录写 skill-result.json，包含 challenge 原值、program（原生可执行文件的绝对路径）、version 和 model（Agent 从 candidates 的 model 中选择兼容的首选旗舰，桌面组件留空）。优先找原生可执行文件；仅官方 npm JavaScript 入口使用实际 Node 绝对路径作为 program，另加 script 字段为包内入口绝对路径。请保证普通终端和 Orca 都能通过 PATH 找到 Agent。无法完成时用 setup_failure 提交具体错误码。

目标为 agy。最低支持版本为 1.5.23，仅限制版本下限，不设置版本上限。任何高于最低版本的现有安装均视为兼容，不得因其高于发布清单中制品版本而报 versionTooNew、降级或覆盖。只有低于最低版本时才通过原安装渠道升级。按下方发布清单选择适合本机的 antigravity-cli 制品，验证摘要后复制或提取其指定成员，到用户 PATH 安装普通原生 agy 入口。已安装版本可核对 Google 对应发行摘要后复用，以 agy --version 验证。

## 制品缓存与下载

制品缓存目录为 `root/artifacts/<artifact.sha256>`，文件名使用清单中的完整小写 SHA-256。安装前先检查该路径。文件存在时运行摘要校验，匹配清单即可直接复用并进入 install 阶段，不要重新下载。摘要不匹配时仅移除该摘要对应的缓存文件，再下载。

下载时写入同目录下唯一的 `.partial` 临时文件，禁止直接覆盖缓存文件。Windows PowerShell 下载前设置 `$ProgressPreference = 'SilentlyContinue'`，并为请求设置明确的超时。下载完成后校验 SHA-256，匹配后再原子移动到摘要缓存路径。任何下载失败或超时都要删除本次 `.partial` 文件，并立即通过 `setup_failure` 报告 `network`，不能把残缺文件送入摘要校验或安装步骤。日志需分别报告缓存命中、下载开始、下载完成、摘要校验和缓存发布，避免长时间没有阶段反馈。

## 发布清单

```json
{
  "schemaVersion": 2,
  "name": "setup-gemini",
  "version": "3.0.3",
  "platform": "gemini",
  "displayName": "Gemini",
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
      "kind": "cli",
      "product": "antigravity-cli",
      "version": "1.5.23",
      "adapter": "antigravity-cli-gemini",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "gemini"
      },
      "artifact": {
        "urls": [
          "https://storage.googleapis.com/antigravity-public/antigravity-cli/1.5.23-4790387785728000/windows-x64/cli_windows_x64.exe"
        ],
        "redirectOrigins": [],
        "sha256": "02707ffb00b92c98e1dcfc86b3e0617fa8bc524b6860a4a79d5e93470ea78e9b",
        "install": {
          "operation": "copyExecutable"
        }
      },
      "lifecycle": {
        "minimum": "1.5.23",
        "channels": [
          "managed"
        ]
      }
    },
    {
      "os": "windows",
      "arch": "arm64",
      "kind": "cli",
      "product": "antigravity-cli",
      "version": "1.5.23",
      "adapter": "antigravity-cli-gemini",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "gemini"
      },
      "artifact": {
        "urls": [
          "https://storage.googleapis.com/antigravity-public/antigravity-cli/1.5.23-4790387785728000/windows-arm/cli_windows_arm64.exe"
        ],
        "redirectOrigins": [],
        "sha256": "9e1ab0875c5eb5f5746b974ac546d58c8db267c7da83f8b9d63eeefaa5b7cc23",
        "install": {
          "operation": "copyExecutable"
        }
      },
      "lifecycle": {
        "minimum": "1.5.23",
        "channels": [
          "managed"
        ]
      }
    },
    {
      "os": "macos",
      "arch": "x64",
      "kind": "cli",
      "product": "antigravity-cli",
      "version": "1.5.23",
      "adapter": "antigravity-cli-gemini",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "gemini"
      },
      "artifact": {
        "urls": [
          "https://storage.googleapis.com/antigravity-public/antigravity-cli/1.5.23-4790387785728000/darwin-x64/cli_mac_x64.tar.gz"
        ],
        "redirectOrigins": [],
        "sha256": "c71caa59a73d76a3fe06062dfed8ed3772366f76716d70f3933aadc109a7650f",
        "install": {
          "operation": "extractExecutable",
          "member": "antigravity"
        }
      },
      "lifecycle": {
        "minimum": "1.5.23",
        "channels": [
          "managed"
        ]
      }
    },
    {
      "os": "macos",
      "arch": "arm64",
      "kind": "cli",
      "product": "antigravity-cli",
      "version": "1.5.23",
      "adapter": "antigravity-cli-gemini",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "gemini"
      },
      "artifact": {
        "urls": [
          "https://storage.googleapis.com/antigravity-public/antigravity-cli/1.5.23-4790387785728000/darwin-arm/cli_mac_arm64.tar.gz"
        ],
        "redirectOrigins": [],
        "sha256": "98bd322ad95bb05f874082d401d6948ccc1cf653333b4c3e9e0235f4f51da407",
        "install": {
          "operation": "extractExecutable",
          "member": "antigravity"
        }
      },
      "lifecycle": {
        "minimum": "1.5.23",
        "channels": [
          "managed"
        ]
      }
    },
    {
      "os": "linux",
      "arch": "x64",
      "kind": "cli",
      "product": "antigravity-cli",
      "version": "1.5.23",
      "adapter": "antigravity-cli-gemini",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "gemini"
      },
      "artifact": {
        "urls": [
          "https://storage.googleapis.com/antigravity-public/antigravity-cli/1.5.23-4790387785728000/linux-x64/cli_linux_x64.tar.gz"
        ],
        "redirectOrigins": [],
        "sha256": "c393f8dbcfc97c1b240b7475500ae18779e84036169b388fabd13f19e29f955c",
        "install": {
          "operation": "extractExecutable",
          "member": "antigravity"
        }
      },
      "lifecycle": {
        "minimum": "1.5.23",
        "channels": [
          "managed"
        ]
      }
    },
    {
      "os": "linux",
      "arch": "arm64",
      "kind": "cli",
      "product": "antigravity-cli",
      "version": "1.5.23",
      "adapter": "antigravity-cli-gemini",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "gemini"
      },
      "artifact": {
        "urls": [
          "https://storage.googleapis.com/antigravity-public/antigravity-cli/1.5.23-4790387785728000/linux-arm/cli_linux_arm64.tar.gz"
        ],
        "redirectOrigins": [],
        "sha256": "ddfafac9ff4370d5d47b62ce941c54489c2baa3d9dfce941807abe98102e9bd9",
        "install": {
          "operation": "extractExecutable",
          "member": "antigravity"
        }
      },
      "lifecycle": {
        "minimum": "1.5.23",
        "channels": [
          "managed"
        ]
      }
    }
  ]
}
```
