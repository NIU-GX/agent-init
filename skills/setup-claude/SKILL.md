---
name: setup-claude
description: 检测、安装和验证 Claude Code 的程序入口。
---

# 安装 Claude Code

用 read 读取 setup-context.json。按本机系统和架构检测、复用或安装下列程序。用 setup_progress 报告 detect、download、install、verify，run_command 指明 purpose。每次使用临时目录暂存，核实制品来源和摘要后安装，保留未知同名程序。用户配置、凭据、备份、还原和供应商切换全部由 CC Switch 管理。禁止读取密钥，禁止编辑 Agent 配置和用户凭据。

核实装好的实际可执行文件及版本，在工作目录写 skill-result.json，包含 challenge 原值、program（原生可执行文件的绝对路径）、version 和 model（Agent 从 candidates 的 model 中选择兼容的首选旗舰，桌面组件留空）。优先找原生可执行文件；仅官方 npm JavaScript 入口使用实际 Node 绝对路径作为 program，另加 script 字段为包内入口绝对路径。请保证普通终端和 Orca 都能通过 PATH 找到 Agent。无法完成时用 setup_failure 提交具体错误码。

按下方发布清单选择本机目标，先核对实际 claude 文件摘要或官方该版本发行清单，再以 --version 检查。缺失时按 target.artifact 下载、验证摘要、安装到用户 PATH。已有官方 npm 或 native 渠道按原渠道复用或升级。

## 发布清单

```json
{
  "schemaVersion": 2,
  "name": "setup-claude",
  "version": "2.0.0",
  "platform": "claude",
  "displayName": "Claude",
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
      "product": "claude-code",
      "version": "2.1.334",
      "adapter": "claude-cli-messages",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "messages"
      },
      "artifact": {
        "urls": [
          "https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/2.1.334/win32-x64/claude.exe"
        ],
        "redirectOrigins": [],
        "sha256": "2d475c75332dfeb351a5b3596afdef2d9c9a221364b8c975c52bf350a3f62886",
        "install": {
          "operation": "copyExecutable"
        }
      },
      "lifecycle": {
        "minimum": "2.1.334",
        "channels": [
          "native",
          "npm",
          "managed"
        ]
      }
    },
    {
      "os": "windows",
      "arch": "arm64",
      "kind": "cli",
      "product": "claude-code",
      "version": "2.1.334",
      "adapter": "claude-cli-messages",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "messages"
      },
      "artifact": {
        "urls": [
          "https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/2.1.334/win32-arm64/claude.exe"
        ],
        "redirectOrigins": [],
        "sha256": "311d82699465cbc7f3e3ac1e6696290526164079bcf039a376a4f3c19fd67c63",
        "install": {
          "operation": "copyExecutable"
        }
      },
      "lifecycle": {
        "minimum": "2.1.334",
        "channels": [
          "native",
          "npm",
          "managed"
        ]
      }
    },
    {
      "os": "macos",
      "arch": "x64",
      "kind": "cli",
      "product": "claude-code",
      "version": "2.1.334",
      "adapter": "claude-cli-messages",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "messages"
      },
      "artifact": {
        "urls": [
          "https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/2.1.334/darwin-x64/claude"
        ],
        "redirectOrigins": [],
        "sha256": "43556d67d6755a222191954ea4f76c8059a0f39b18b62b80f556da469c4809a1",
        "install": {
          "operation": "copyExecutable"
        }
      },
      "lifecycle": {
        "minimum": "2.1.334",
        "channels": [
          "native",
          "npm",
          "managed"
        ]
      }
    },
    {
      "os": "macos",
      "arch": "arm64",
      "kind": "cli",
      "product": "claude-code",
      "version": "2.1.334",
      "adapter": "claude-cli-messages",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "messages"
      },
      "artifact": {
        "urls": [
          "https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/2.1.334/darwin-arm64/claude"
        ],
        "redirectOrigins": [],
        "sha256": "99400f510692e6ff7ce1a5b816c2e88ad5ac8f67e4aac6dfca57d3ac6f6a127d",
        "install": {
          "operation": "copyExecutable"
        }
      },
      "lifecycle": {
        "minimum": "2.1.334",
        "channels": [
          "native",
          "npm",
          "managed"
        ]
      }
    },
    {
      "os": "linux",
      "arch": "x64",
      "kind": "cli",
      "product": "claude-code",
      "version": "2.1.334",
      "adapter": "claude-cli-messages",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "messages"
      },
      "artifact": {
        "urls": [
          "https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/2.1.334/linux-x64/claude"
        ],
        "redirectOrigins": [],
        "sha256": "38f89b5acce0c658cd0145adb53b27bcd26fa046f068d858f2df98c9f0467b05",
        "install": {
          "operation": "copyExecutable"
        }
      },
      "lifecycle": {
        "minimum": "2.1.334",
        "channels": [
          "native",
          "npm",
          "managed"
        ]
      }
    },
    {
      "os": "linux",
      "arch": "arm64",
      "kind": "cli",
      "product": "claude-code",
      "version": "2.1.334",
      "adapter": "claude-cli-messages",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "messages"
      },
      "artifact": {
        "urls": [
          "https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/2.1.334/linux-arm64/claude"
        ],
        "redirectOrigins": [],
        "sha256": "a15c00ae43f61525d9820ba3b7c723093228dcb5ed26c1285ca9760f7c95adf9",
        "install": {
          "operation": "copyExecutable"
        }
      },
      "lifecycle": {
        "minimum": "2.1.334",
        "channels": [
          "native",
          "npm",
          "managed"
        ]
      }
    }
  ]
}
```
