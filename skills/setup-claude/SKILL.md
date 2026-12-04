---
name: setup-claude
description: 当用户在安装助手中选择 Claude 并提交 Token Matrix 密钥后，按服务端发布记录安装或复用指定客户端，配置 Claude 网关并验证真实连接。
---

# 准备 Claude Code 客户端

## 准备客户端

任务上下文里的 `target` 是本机对应的发布记录，`root` 是应用数据目录。调用 `setup_progress` 报告实际阶段。用 `run_command` 执行本机命令，Windows 使用 PowerShell，macOS 和 Linux 使用 sh。只处理用户选定的产品、安装渠道和连接。

1. 用 `Get-Command -All` 或 `command -v` 查找普通入口，解析链接或 npm 包装器，读取包标识并运行 `--version`。同时检查 npm 全局前缀、用户的 `.local/bin`、本应用的 `root/bin` 和历史 `root/clients` 安装记录。识别 CLI 与 Desktop。路径冲突、权限错误或来源不明时停止，保留原安装。
2. 以 `lifecycle.minimum` 为最低版本，缺省时使用 `target.version`。等于或高于最低版本（含更高的次版本和主版本）时报告 `preparation=reuse` 并复用原入口。版本偏低时报告 `upgrade`，仅沿 `target.lifecycle.channels` 允许的原渠道升级到目标版本。对于 npm，核对 `npm ls --global --long --json` 的官方包和原 prefix，再用该 prefix 安装精确版本并复核相同入口。受管理安装在相邻的新版本目录完成准备，核实后原子切换普通入口。重试时重新检测，清理本次未完成的暂存。
3. 确认缺失后报告 `install`。通过 `fetch_artifact` 获取已核对 SHA-256 的本机制品。解包到 `root/pi-clients/<平台>/<版本>` 的同卷暂存目录；只取清单声明的成员，拒绝越界路径、特殊文件和链接。先核对版本，再发布目录。创建用户可直接调用的原命令，复用已在 PATH 的用户 bin 目录；如需添加本应用的 bin，只合并当前用户 PATH，保留既有值。不要覆盖其他工具的同名入口。
4. 对 Desktop 目标，按清单限定的 OS 包管理器核对包标识、发布者、应用标识和实际可执行文件，通过原系统渠道安装或升级。CLI 和桌面入口分别核对。

## 平台操作

Claude Code 的 npm 包是 `@anthropic-ai/claude-code`。官方原生安装使用其原有安装程序执行 `install <目标版本>` 并复核原入口。受管理的新安装将 `copyExecutable` 制品复制为 claude 或 claude.exe，Unix 设置执行位。

调用 `connection_files`，使用返回的持久化 `settings.json` 草稿。`$schema` 使用 `https://json.schemastore.org/claude-code-settings.json`，`model` 使用绑定模型。在 `env` 中设置 `ANTHROPIC_BASE_URL = https://token-matrix.com`、`ANTHROPIC_AUTH_TOKEN = <YOUR_API_KEY>` 和 `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC = "1"`。保留占位符，由验收工具在写入时填入本次 Key。

Windows、macOS 和 Linux 均使用用户配置文件。工具遵循 `CLAUDE_CONFIG_DIR`，默认使用用户主目录下的 `.claude/settings.json`。它负责合并已有 env、替换旧的 apiKeyHelper、备份及恢复；无需执行 shell 的 export、set 或修改系统环境变量。

## 验收

只编辑工具返回的草稿，仅更改当前连接的字段，扩展会和已有用户配置合并。禁止读取、回显或向模型请求密钥正文。使用 `verify_client` 提交实际原生程序路径和 `claude --version` 输出中的三段版本号（`version`）；对于 npm JS 入口，提交实际 Node 的 program 和包内 script。工具在空项目目录运行普通客户端，核对真实回复；失败时按诊断调整草稿或选择清单内的其他候选并复验。只有工具返回 ready 才算完成。已确认无法继续时，用 setup_failure 报告对应原因。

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
