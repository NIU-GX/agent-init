---
name: setup-gemini
description: 用户在安装助手选择 Gemini 并提交 Token Matrix API Key 后，通过 Pi 宿主安装、配置并验证负责人发布的 Gemini 平台客户端。
---

# 准备 Gemini 平台客户端

先读取任务上下文中的 `target.product`，只执行对应产品一节的安装和验收步骤。

## Antigravity CLI（`antigravity-cli`）

使用任务上下文中的 `target` 确认操作系统、架构、版本和制品。`root` 是安装助手的数据目录。Antigravity CLI 的普通入口在 Windows 为 `agy.exe`，在 macOS 和 Linux 为 `agy`。

### 检测与安装

1. 首先空参数调用 `verify_client({})`。宿主查找唯一的原生 agy，核实制品来源并使用当前绑定的模型验证连接。返回 ready 即完成。只有返回 inspectRequired 才需要手工定位入口。通过 `setup_progress` 报告 `detect`。使用 `run_command` 查找 PATH 和用户安装目录中的 agy，包括 `~/.local/bin`、`root/bin` 以及 `root/pi-clients/antigravity`。解析符号链接或包装器，确定实际原生可执行文件。Windows 用 `Get-Command agy.exe -All` 查找原生程序。Unix 用 `command -v`。若存在多个相互冲突的入口或无法核实来源，报告 `unknownSource` 并保留原安装。
2. 找到原生入口后将绝对路径提交给 `verify_client`。agy 自动更新可能保留原版本目录。宿主先核对清单制品，摘要改变时使用 Google 对应系统和架构的稳定版清单核验。Windows 比对可执行文件，macOS 和 Linux 比对校验过的归档成员。核实达到或高于 `lifecycle.minimum` 的版本即可复用。已有低版本仅在能根据本应用此前记录核实该安装和原渠道时升级，并报告 `upgrade`；来源不明或没有适用升级渠道时保留原安装并报告原因。
3. 确认缺失时报告 `preparation=install`。用 `fetch_artifact` 获取并校验本机目标的制品。Windows 按 `copyExecutable` 复制为 `agy.exe`。macOS 和 Linux 按 `extractExecutable` 仅提取 `target.artifact.install.member` 指定的普通文件，命名为 `agy` 并设置执行位。Linux 清单提供 glibc 发行版，musl 环境应报告当前目标不可用。
4. 在 `root/pi-clients/antigravity` 的同卷暂存目录准备文件，核对 `--version` 后再切换到目标版本目录。将原生程序所在目录接入用户 PATH，或在已有用户命令目录建立指向它的符号链接。遇到旧版 Token Matrix 启动脚本时，先定位其指向的原生程序并核对摘要；验证工具会在成功后迁移带标记的旧入口。失败时清理本次暂存文件。需要更换既有受管版本时，保留旧入口直到新版本可正常调用。

### 连接与验证

1. 报告 `configure`，调用 `connection_files` 获取 `settings.json` 草稿。保留草稿中的 `"modelProvider": "gemini"`。验证工具会把这个字段合并至当前用户的 `~/.gemini/antigravity-cli/settings.json`。
2. 报告 `verify`，向 `verify_client` 提供核实过的原生程序绝对路径。工具使用本次绑定的服务根地址作为 `GOOGLE_GEMINI_BASE_URL`，从绑定凭据提供 `GEMINI_API_KEY`，以 `agy --model gemini-api://<模型调用名>` 验证真实回复。切换候选模型时传 `candidate`。勿用命令读取密钥、把密钥写入草稿或创建 agy 启动脚本。
3. 收到 `ready` 后告知用户本次验证的模型调用名。Windows 使用当前用户的环境变量，需退出并重新打开终端应用。macOS 和 Linux 在用户专属文件中保存环境值，由当前 Bash、Zsh、Fish 或 sh 的启动文件加载，新终端即可使用。上述变量也对从新终端启动的其他程序可见。
4. 普通终端可以输入 `agy` 启动原生程序。要使用刚验证的模型，请给出带实际调用名的 `agy --model gemini-api://<模型调用名>`。若工具报告冲突或验证失败，报告具体原因。

## Gemini CLI（`gemini-cli`）


### 优先复用

首次直接调用 `prepare_gemini({})`。它识别普通 Gemini 入口、准备默认连接并启动实际客户端验收。返回 ready 即完成。仅在未识别入口、版本不兼容或需要修复时继续下列检查。确认实际 Node 和 Gemini JS 的绝对路径后，将 program、script 一起传给 prepare_gemini。模型不可用时可另传本次候选编号。避免逐个读取已由工具处理的配置文件。

### 准备客户端

任务上下文里的 `target` 是本机对应的发布记录，`root` 是应用数据目录。调用 `setup_progress` 报告实际阶段。用 `run_command` 执行本机命令，Windows 使用 PowerShell，macOS 和 Linux 使用 sh。只处理用户选定的产品、安装渠道和连接。

1. 用 `Get-Command -All` 或 `command -v` 查找普通入口，解析链接或 npm 包装器，读取包标识并运行 `--version`。同时检查 npm 全局前缀、用户的 `.local/bin`、本应用的 `root/bin` 和历史 `root/clients` 安装记录。识别 CLI 与 Desktop。路径冲突、权限错误、来源不明、版本过高均应停止，保留原安装。
2. 兼容时报告 `preparation=reuse` 并复用原入口。版本偏低时报告 `upgrade`，仅沿 `target.lifecycle.channels` 允许的原渠道升级到目标版本。对于 npm，核对 `npm ls --global --long --json` 的官方包和原 prefix，再用该 prefix 安装精确版本并复核相同入口。受管理安装在相邻的新版本目录完成准备，核实后原子切换普通入口。重试时重新检测，清理本次未完成的暂存。
3. 确认缺失后报告 `install`。通过 `fetch_artifact` 获取已核对 SHA-256 的本机制品。解包到 `root/pi-clients/<平台>/<版本>` 的同卷暂存目录；只取清单声明的成员，拒绝越界路径、特殊文件和链接。先核对版本，再发布目录。创建用户可直接调用的原命令，复用已在 PATH 的用户 bin 目录；如需添加本应用的 bin，只合并当前用户 PATH，保留既有值。不要覆盖其他工具的同名入口。
4. 对 Desktop 目标，按清单限定的 OS 包管理器核对包标识、发布者、应用标识和实际可执行文件，通过原系统渠道安装或升级。CLI 和桌面入口分别核对。

### 平台操作

Gemini CLI 的 npm 包是 `@google/gemini-cli`。受管理的新安装使用 `fetch_artifact` 得到客户端包，并传 `runtime="node"` 获取清单指定的 Node 制品。从 Node 归档提取指定成员，将客户端的 package/ 解到同一版本目录，按 package.json 的 bin 确定 gemini.js。为普通 gemini 命令创建调用这份 Node 和 JS 的包装器，Unix 设置执行位。

调用 `connection_files`，保留其他设置，在 settings.json 草稿中令 `model.name` 为所选模型，`security.auth.selectedType` 为字面字符串 `${TOKEN_MATRIX_GEMINI_AUTH:-gateway}`。在 .env 草稿保留无关字段，仅保留一次 `GOOGLE_GEMINI_BASE_URL=<绑定网关>` 和 `TOKEN_MATRIX_GEMINI_AUTH=gemini-api-key`，清理冲突的 GEMINI_API_KEY 和 GEMINI_MODEL。验收工具通过 Gemini 自身的凭据后端绑定 Key。原生协议被 Key 分组拒绝时，工具自动按发布清单切换协议，优先尝试本次 Pi 已成功使用的接口。每次均使用普通 Gemini 入口复验。可恢复错误按回执修复，所有授权方案耗尽时报告具体原因。

### 验收

只编辑工具返回的草稿，仅更改当前连接的字段，扩展会和已有用户配置合并。禁止读取、回显或向模型请求密钥正文。使用 `verify_client` 提交实际原生程序路径；对于 npm JS 入口，提交实际 Node 的 program 和包内 script。工具在空项目目录运行普通客户端，核对真实回复；失败时按诊断调整草稿或选择清单内的其他候选并复验。只有工具返回 ready 才算完成。已确认无法继续时，用 setup_failure 报告对应原因。

## 发布清单

```json
{
  "schemaVersion": 2,
  "name": "setup-gemini",
  "version": "2.1.0",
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
      "product": "gemini-cli",
      "version": "0.72.0",
      "adapter": "gemini-cli-generative-ai",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "gemini",
        "fallbackProtocols": ["openai-responses", "openai-completions"]
      },
      "artifact": {
        "urls": [
          "https://registry.npmjs.org/@google/gemini-cli/-/gemini-cli-0.72.0.tgz"
        ],
        "redirectOrigins": [],
        "sha256": "ab9914c5947dd013afa8d8d9177d2950f3149a0ba7a211dcb2ea79ee97f3a236",
        "install": {
          "operation": "extractPackage"
        }
      },
      "runtimes": [
        {
          "id": "node",
          "version": "24.23.0",
          "artifact": {
            "urls": [
              "https://nodejs.org/dist/v24.23.0/node-v24.23.0-win-x64.zip"
            ],
            "redirectOrigins": [],
            "sha256": "7f8cb5585b380e593928948c25f94dedea987f5f5a8d51fbbf3b2a1511cc8772",
            "install": {
              "operation": "extractExecutable",
              "member": "node-v24.23.0-win-x64/node.exe"
            }
          }
        }
      ],
      "lifecycle": {
        "minimum": "0.72.0",
        "maximum": "0.72.0",
        "channels": [
          "npm",
          "managed"
        ]
      }
    },
    {
      "os": "windows",
      "arch": "arm64",
      "kind": "cli",
      "product": "gemini-cli",
      "version": "0.72.0",
      "adapter": "gemini-cli-generative-ai",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "gemini",
        "fallbackProtocols": ["openai-responses", "openai-completions"]
      },
      "artifact": {
        "urls": [
          "https://registry.npmjs.org/@google/gemini-cli/-/gemini-cli-0.72.0.tgz"
        ],
        "redirectOrigins": [],
        "sha256": "ab9914c5947dd013afa8d8d9177d2950f3149a0ba7a211dcb2ea79ee97f3a236",
        "install": {
          "operation": "extractPackage"
        }
      },
      "runtimes": [
        {
          "id": "node",
          "version": "24.23.0",
          "artifact": {
            "urls": [
              "https://nodejs.org/dist/v24.23.0/node-v24.23.0-win-arm64.zip"
            ],
            "redirectOrigins": [],
            "sha256": "aae1d7736df4a9ba8d29aa4e15690b067f3444d19c1988ffddc9edfa7e9fc348",
            "install": {
              "operation": "extractExecutable",
              "member": "node-v24.23.0-win-arm64/node.exe"
            }
          }
        }
      ],
      "lifecycle": {
        "minimum": "0.72.0",
        "maximum": "0.72.0",
        "channels": [
          "npm",
          "managed"
        ]
      }
    },
    {
      "os": "macos",
      "arch": "x64",
      "kind": "cli",
      "product": "gemini-cli",
      "version": "0.72.0",
      "adapter": "gemini-cli-generative-ai",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "gemini",
        "fallbackProtocols": ["openai-responses", "openai-completions"]
      },
      "artifact": {
        "urls": [
          "https://registry.npmjs.org/@google/gemini-cli/-/gemini-cli-0.72.0.tgz"
        ],
        "redirectOrigins": [],
        "sha256": "ab9914c5947dd013afa8d8d9177d2950f3149a0ba7a211dcb2ea79ee97f3a236",
        "install": {
          "operation": "extractPackage"
        }
      },
      "runtimes": [
        {
          "id": "node",
          "version": "24.23.0",
          "artifact": {
            "urls": [
              "https://nodejs.org/dist/v24.23.0/node-v24.23.0-darwin-x64.tar.gz"
            ],
            "redirectOrigins": [],
            "sha256": "fea7684ed898b204119a840a8283e7062eb61c5a185c1965996d2ebfc36ef666",
            "install": {
              "operation": "extractExecutable",
              "member": "node-v24.23.0-darwin-x64/bin/node"
            }
          }
        }
      ],
      "lifecycle": {
        "minimum": "0.72.0",
        "maximum": "0.72.0",
        "channels": [
          "npm",
          "managed"
        ]
      }
    },
    {
      "os": "macos",
      "arch": "arm64",
      "kind": "cli",
      "product": "gemini-cli",
      "version": "0.72.0",
      "adapter": "gemini-cli-generative-ai",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "gemini",
        "fallbackProtocols": ["openai-responses", "openai-completions"]
      },
      "artifact": {
        "urls": [
          "https://registry.npmjs.org/@google/gemini-cli/-/gemini-cli-0.72.0.tgz"
        ],
        "redirectOrigins": [],
        "sha256": "ab9914c5947dd013afa8d8d9177d2950f3149a0ba7a211dcb2ea79ee97f3a236",
        "install": {
          "operation": "extractPackage"
        }
      },
      "runtimes": [
        {
          "id": "node",
          "version": "24.23.0",
          "artifact": {
            "urls": [
              "https://nodejs.org/dist/v24.23.0/node-v24.23.0-darwin-arm64.tar.gz"
            ],
            "redirectOrigins": [],
            "sha256": "fceeebf57c1f4f18aa6aa92114e60e3a55fa8a31210fffac52a2886b24a957c6",
            "install": {
              "operation": "extractExecutable",
              "member": "node-v24.23.0-darwin-arm64/bin/node"
            }
          }
        }
      ],
      "lifecycle": {
        "minimum": "0.72.0",
        "maximum": "0.72.0",
        "channels": [
          "npm",
          "managed"
        ]
      }
    },
    {
      "os": "linux",
      "arch": "x64",
      "kind": "cli",
      "product": "gemini-cli",
      "version": "0.72.0",
      "adapter": "gemini-cli-generative-ai",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "gemini",
        "fallbackProtocols": ["openai-responses", "openai-completions"]
      },
      "artifact": {
        "urls": [
          "https://registry.npmjs.org/@google/gemini-cli/-/gemini-cli-0.72.0.tgz"
        ],
        "redirectOrigins": [],
        "sha256": "ab9914c5947dd013afa8d8d9177d2950f3149a0ba7a211dcb2ea79ee97f3a236",
        "install": {
          "operation": "extractPackage"
        }
      },
      "runtimes": [
        {
          "id": "node",
          "version": "24.23.0",
          "artifact": {
            "urls": [
              "https://nodejs.org/dist/v24.23.0/node-v24.23.0-linux-x64.tar.xz"
            ],
            "redirectOrigins": [],
            "sha256": "2fc22187ff0f84142061112bb34fa8e1f5161172f0735b8aa98ba45917fa2369",
            "install": {
              "operation": "extractExecutable",
              "member": "node-v24.23.0-linux-x64/bin/node"
            }
          }
        }
      ],
      "lifecycle": {
        "minimum": "0.72.0",
        "maximum": "0.72.0",
        "channels": [
          "npm",
          "managed"
        ]
      }
    },
    {
      "os": "linux",
      "arch": "arm64",
      "kind": "cli",
      "product": "gemini-cli",
      "version": "0.72.0",
      "adapter": "gemini-cli-generative-ai",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "gemini",
        "fallbackProtocols": ["openai-responses", "openai-completions"]
      },
      "artifact": {
        "urls": [
          "https://registry.npmjs.org/@google/gemini-cli/-/gemini-cli-0.72.0.tgz"
        ],
        "redirectOrigins": [],
        "sha256": "ab9914c5947dd013afa8d8d9177d2950f3149a0ba7a211dcb2ea79ee97f3a236",
        "install": {
          "operation": "extractPackage"
        }
      },
      "runtimes": [
        {
          "id": "node",
          "version": "24.23.0",
          "artifact": {
            "urls": [
              "https://nodejs.org/dist/v24.23.0/node-v24.23.0-linux-arm64.tar.xz"
            ],
            "redirectOrigins": [],
            "sha256": "2887a787e600588c0bac69748f8544b5627aff1e6957634225e6f59940297d7b",
            "install": {
              "operation": "extractExecutable",
              "member": "node-v24.23.0-linux-arm64/bin/node"
            }
          }
        }
      ],
      "lifecycle": {
        "minimum": "0.72.0",
        "maximum": "0.72.0",
        "channels": [
          "npm",
          "managed"
        ]
      }
    },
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
