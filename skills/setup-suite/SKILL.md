---
name: setup-suite
description: 按安装计划检测、安装和验证工作台及已授权的 Agent。
---

# 安装工作环境

读取 setup-context.json，只执行 platform 指定的一个组件。ccswitch、orca、codex、claude、agy 分别对应下面同名章节。不要安装其他组件。宿主负责组件顺序、配置导入和连接验收。

用 read 读取 setup-context.json。按本机系统和架构检测、复用或安装下列程序。用 setup_progress 报告 detect、download、install、verify，run_command 指明 purpose。每次使用临时目录暂存，核实制品来源和摘要后安装，保留未知同名程序。用户配置、凭据、备份、还原和供应商切换全部由 CC Switch 管理。禁止读取密钥，禁止编辑 Agent 配置和用户凭据。
核实装好的实际可执行文件及版本，在工作目录写 skill-result.json，包含 challenge 原值、program（原生可执行文件的绝对路径）、version 和 model（Agent 从 candidates 的 model 中选择兼容的首选旗舰，桌面组件留空）。优先找原生可执行文件；仅官方 npm JavaScript 入口使用实际 Node 绝对路径作为 program，另加 script 字段为包内入口绝对路径。请保证普通终端和 Orca 都能通过 PATH 找到 Agent。无法完成时用 setup_failure 提交具体错误码。

## ccswitch

从下方 components[platform].targets 按 os 和 arch 选择唯一目标（x86_64 对应 x64，aarch64 对应 arm64）。新安装使用 target.version，按顺序尝试 artifact.urls 中的 HTTPS 地址，安装前核对 artifact.sha256。缺少匹配目标或有效摘要时终止安装。在已装版本满足最低要求时核实包来源并复用；需要更新时使用原安装渠道。Windows 安装后从注册信息和应用目录核对真实 exe。macOS 核对签名和 bundle 标识，回执为 .app 包内真正的可执行文件。Linux 优先使用已注册的系统安装，否则将已校验的 AppImage 安装到用户应用目录并设置执行位。仅回传实际 GUI 入口，禁止返回安装器、快捷方式或 shell。
官方仓库为 farion1231/cc-switch。以目标 lifecycle.minimum 与 setup-context.json 的 minimumVersion 中较高者为最低版本，无版本上限。已安装且达标时直接复用，禁止降级。低于最低版本时从原渠道升级并重新读取实际产品版本，仍过低则报告 upgradeRequired；无法读取则报告 clientVersionFailed。回执 version 写入核实过的产品语义版本（如 1.2.3），不可用下载标签代替实测版本。Windows 选择对应架构的 MSI，macOS 使用官方 DMG。Linux 使用 AppImage 时可由本助手直接将 ccswitch:// 链接作为参数传入，无需注册系统协议。

## orca

从下方 components[platform].targets 按 os 和 arch 选择唯一目标（x86_64 对应 x64，aarch64 对应 arm64）。新安装使用 target.version，按顺序尝试 artifact.urls 中的 HTTPS 地址，安装前核对 artifact.sha256。缺少匹配目标或有效摘要时终止安装。在已装版本满足最低要求时核实包来源并复用；需要更新时使用原安装渠道。Windows 安装后从注册信息和应用目录核对真实 exe。macOS 核对签名和 bundle 标识，回执为 .app 包内真正的可执行文件。Linux 优先使用已注册的系统安装，否则将已校验的 AppImage 安装到用户应用目录并设置执行位。仅回传实际 GUI 入口，禁止返回安装器、快捷方式或 shell。
官方仓库为 stablyai/orca。以目标 lifecycle.minimum 与 setup-context.json 的 minimumVersion 中较高者为最低版本，无版本上限。已安装且达标时直接复用，禁止降级。低于最低版本时从原渠道升级并重新读取实际产品版本，仍过低则报告 upgradeRequired；无法读取则报告 clientVersionFailed。回执 version 写入核实过的产品语义版本（如 1.2.3），不可用下载标签代替实测版本。Windows 使用当架构 orca-windows-setup 安装程序并等待安装结束。仅从注册表卸载项、PATH 查询结果和已知安装目录（%LOCALAPPDATA%\Programs\Orca\Orca.exe、%LOCALAPPDATA%\Programs\orca\Orca.exe）检测及核实应用版本。禁止 where /R、Get-ChildItem -Recurse、find 或其他全盘递归搜索。macOS 使用对应架构的 dmg。Agent 可用性由助手在 Agent 安装后按核验回执配置 Orca 启动环境。

## codex

安装前先检测 npm（Windows 使用 npm.cmd）。npm 可用时，查询官方注册表的稳定版和 dist.integrity，然后通过 npm install --global --registry=https://registry.npmjs.org 安装该精确版本的 @openai/codex；由 npm 校验包完整性。使用 npm root -g 定位包和当前架构的原生入口并执行 --version。不要把桌面应用内嵌的 codex.exe 当作已安装的 CLI。仅当 npm 不可用或官方 npm 安装失败时改走下述 GitHub Release 渠道。

从普通终端解析 codex。通过 @openai/codex 的 package.json、bin 和 npm 全局前缀验证 npm 安装。缺失时从官方 npm 注册表安装 @openai/codex，验证 npm integrity 和 codex --version。也可使用 openai/codex 的 GitHub Releases 当前架构稳定版，以该 release 提供的 SHA-256 校验后安装到用户 PATH。目标为官方 Codex CLI。优先回传已验的原生 codex 二进制，npm 包入口允许 bin/codex.js。
下方 Desktop 清单仅供旧版目录预览，当前 Orca 流程使用上面的 CLI 渠道。

## claude

按下方发布清单选择本机目标，先核对实际 claude 文件摘要或官方该版本发行清单，再以 --version 检查。缺失时按 target.artifact 下载、验证摘要、安装到用户 PATH。已有官方 npm 或 native 渠道按原渠道复用或升级。

## agy

目标为 agy。最低支持版本为 1.5.23，仅限制版本下限，不设置版本上限。任何高于最低版本的现有安装均视为兼容，不得因其高于发布清单中制品版本而报 versionTooNew、降级或覆盖。只有低于最低版本时才通过原安装渠道升级。按下方发布清单选择适合本机的 antigravity-cli 制品，验证摘要后复制或提取其指定成员，到用户 PATH 安装普通原生 agy 入口。已安装版本可核对 Google 对应发行摘要后复用，以 agy --version 验证。

## 制品缓存与下载

制品缓存目录为 `root/artifacts/<artifact.sha256>`，文件名使用清单中的完整小写 SHA-256。安装前先检查该路径。文件存在时运行摘要校验，匹配清单即可直接复用并进入 install 阶段，不要重新下载。摘要不匹配时仅移除该摘要对应的缓存文件，再下载。

下载时写入同目录下唯一的 `.partial` 临时文件，禁止直接覆盖缓存文件。Windows PowerShell 下载前设置 `$ProgressPreference = 'SilentlyContinue'`，并为请求设置明确的超时。下载完成后校验 SHA-256，匹配后再原子移动到摘要缓存路径。任何下载失败或超时都要删除本次 `.partial` 文件，。CC Switch 和 Orca 有备用地址时继续尝试下一个地址；其余情况立即通过 `setup_failure` 报告 `network`，不能把残缺文件送入摘要校验或安装步骤。日志需分别报告缓存命中、下载开始、下载完成、摘要校验和缓存发布，避免长时间没有阶段反馈。

## 发布清单

```json
{
  "components": {
    "ccswitch": {
      "targets": [
        {
          "os": "windows",
          "arch": "x64",
          "version": "4.0.51",
          "format": "msi",
          "artifact": {
            "urls": [
              "https://github.com/farion1231/cc-switch/releases/download/v4.0.51/CC-Switch-v4.0.51-Windows.msi"
            ],
            "sha256": "01e4872affe99a504bd04cc48205c36de296f7de6aee23cece5ce5cf14caad75"
          },
          "lifecycle": {
            "minimum": "4.0.50"
          }
        },
        {
          "os": "windows",
          "arch": "arm64",
          "version": "4.0.51",
          "format": "msi",
          "artifact": {
            "urls": [
              "https://github.com/farion1231/cc-switch/releases/download/v4.0.51/CC-Switch-v4.0.51-Windows-arm64.msi"
            ],
            "sha256": "be760a200642c2d00fbf1a6e578273ede3c8c7992b3f9a52159132937346b453"
          },
          "lifecycle": {
            "minimum": "4.0.50"
          }
        },
        {
          "os": "macos",
          "arch": "x64",
          "version": "4.0.51",
          "format": "dmg",
          "artifact": {
            "urls": [
              "https://github.com/farion1231/cc-switch/releases/download/v4.0.51/CC-Switch-v4.0.51-macOS.dmg"
            ],
            "sha256": "3cdab9f340c132f02fe54ebf9cbf2ba713d8ec2e0823e15b1c39ef5e52a61d86"
          },
          "lifecycle": {
            "minimum": "4.0.50"
          }
        },
        {
          "os": "macos",
          "arch": "arm64",
          "version": "4.0.51",
          "format": "dmg",
          "artifact": {
            "urls": [
              "https://github.com/farion1231/cc-switch/releases/download/v4.0.51/CC-Switch-v4.0.51-macOS.dmg"
            ],
            "sha256": "3cdab9f340c132f02fe54ebf9cbf2ba713d8ec2e0823e15b1c39ef5e52a61d86"
          },
          "lifecycle": {
            "minimum": "4.0.50"
          }
        },
        {
          "os": "linux",
          "arch": "x64",
          "version": "4.0.51",
          "format": "AppImage",
          "artifact": {
            "urls": [
              "https://github.com/farion1231/cc-switch/releases/download/v4.0.51/CC-Switch-v4.0.51-Linux-x86_64.AppImage"
            ],
            "sha256": "3fe6aa461ae0f7a4be777eceaca737dc2531713d06b423aa27128d0c1c66126d"
          },
          "lifecycle": {
            "minimum": "4.0.50"
          }
        },
        {
          "os": "linux",
          "arch": "arm64",
          "version": "4.0.51",
          "format": "AppImage",
          "artifact": {
            "urls": [
              "https://github.com/farion1231/cc-switch/releases/download/v4.0.51/CC-Switch-v4.0.51-Linux-arm64.AppImage"
            ],
            "sha256": "3d26496e999c5e79a33c3b140b91eda0f9a14167b6f10c1f5c7cddc17ebf44b0"
          },
          "lifecycle": {
            "minimum": "4.0.50"
          }
        }
      ]
    },
    "orca": {
      "targets": [
        {
          "os": "windows",
          "arch": "x64",
          "version": "1.4.299",
          "format": "exe",
          "artifact": {
            "urls": [
              "https://github.com/stablyai/orca/releases/download/v1.4.299/orca-windows-setup.exe"
            ],
            "sha256": "103b4cbf9929b3ecb3715a805fced8103af104a5000ce0ce5c62177815dcbdda"
          },
          "lifecycle": {
            "minimum": "1.4.298"
          }
        },
        {
          "os": "windows",
          "arch": "arm64",
          "version": "1.4.299",
          "format": "exe",
          "artifact": {
            "urls": [
              "https://github.com/stablyai/orca/releases/download/v1.4.299/orca-windows-setup-arm64.exe"
            ],
            "sha256": "ae5cae8c858f8c000f72affe7eca9e8fe0fc1f430c986b15b829663e05eb5c60"
          },
          "lifecycle": {
            "minimum": "1.4.298"
          }
        },
        {
          "os": "macos",
          "arch": "x64",
          "version": "1.4.299",
          "format": "dmg",
          "artifact": {
            "urls": [
              "https://github.com/stablyai/orca/releases/download/v1.4.299/orca-macos-x64.dmg"
            ],
            "sha256": "b4844ab53d56ecc7478d13bf06a66371aa497e1899f60a640d32786e6d1854f4"
          },
          "lifecycle": {
            "minimum": "1.4.298"
          }
        },
        {
          "os": "macos",
          "arch": "arm64",
          "version": "1.4.299",
          "format": "dmg",
          "artifact": {
            "urls": [
              "https://github.com/stablyai/orca/releases/download/v1.4.299/orca-macos-arm64.dmg"
            ],
            "sha256": "cb7d274e953344a2ffa96e130ef496b4b3099d8f36fb4b921bacf41fbdcfeead"
          },
          "lifecycle": {
            "minimum": "1.4.298"
          }
        },
        {
          "os": "linux",
          "arch": "x64",
          "version": "1.4.299",
          "format": "AppImage",
          "artifact": {
            "urls": [
              "https://github.com/stablyai/orca/releases/download/v1.4.299/orca-linux.AppImage"
            ],
            "sha256": "b76cd27a8de4d1e7f6976ee6b1ff015e1288b917dcf0f5c87c64a24619441814"
          },
          "lifecycle": {
            "minimum": "1.4.298"
          }
        },
        {
          "os": "linux",
          "arch": "arm64",
          "version": "1.4.299",
          "format": "AppImage",
          "artifact": {
            "urls": [
              "https://github.com/stablyai/orca/releases/download/v1.4.299/orca-linux-arm64.AppImage"
            ],
            "sha256": "d89ef677ad91f42f1ba8caba2cc4249d6dcd9d6621c41e09f177686b77a25bdf"
          },
          "lifecycle": {
            "minimum": "1.4.298"
          }
        }
      ]
    },
    "codex": {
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
    },
    "claude": {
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
    },
    "gemini": {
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
  }
}
```
