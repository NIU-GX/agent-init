---
name: setup-gemini
description: 用户在安装助手选择 Gemini 并提交 Token Matrix API Key 后，通过 Pi 宿主安装、配置并验证负责人发布的 Gemini 平台客户端。
---

# 准备 Gemini 客户端

## 优先复用

首次直接调用 `prepare_gemini({})`。它识别普通 Gemini 入口、准备默认连接并启动实际客户端验收。返回 ready 即完成。仅在未识别入口、版本不兼容或需要修复时继续下列检查。确认实际 Node 和 Gemini JS 的绝对路径后，将 program、script 一起传给 prepare_gemini。模型不可用时可另传本次候选编号。避免逐个读取已由工具处理的配置文件。

## 准备客户端

任务上下文里的 `target` 是本机对应的发布记录，`root` 是应用数据目录。调用 `setup_progress` 报告实际阶段。用 `run_command` 执行本机命令，Windows 使用 PowerShell，macOS 和 Linux 使用 sh。只处理用户选定的产品、安装渠道和连接。

1. 用 `Get-Command -All` 或 `command -v` 查找普通入口，解析链接或 npm 包装器，读取包标识并运行 `--version`。同时检查 npm 全局前缀、用户的 `.local/bin`、本应用的 `root/bin` 和历史 `root/clients` 安装记录。识别 CLI 与 Desktop。路径冲突、权限错误、来源不明、版本过高均应停止，保留原安装。
2. 兼容时报告 `preparation=reuse` 并复用原入口。版本偏低时报告 `upgrade`，仅沿 `target.lifecycle.channels` 允许的原渠道升级到目标版本。对于 npm，核对 `npm ls --global --long --json` 的官方包和原 prefix，再用该 prefix 安装精确版本并复核相同入口。受管理安装在相邻的新版本目录完成准备，核实后原子切换普通入口。重试时重新检测，清理本次未完成的暂存。
3. 确认缺失后报告 `install`。通过 `fetch_artifact` 获取已核对 SHA-256 的本机制品。解包到 `root/pi-clients/<平台>/<版本>` 的同卷暂存目录；只取清单声明的成员，拒绝越界路径、特殊文件和链接。先核对版本，再发布目录。创建用户可直接调用的原命令，复用已在 PATH 的用户 bin 目录；如需添加本应用的 bin，只合并当前用户 PATH，保留既有值。不要覆盖其他工具的同名入口。
4. 对 Desktop 目标，按清单限定的 OS 包管理器核对包标识、发布者、应用标识和实际可执行文件，通过原系统渠道安装或升级。CLI 和桌面入口分别核对。

## 平台操作

Gemini CLI 的 npm 包是 `@google/gemini-cli`。受管理的新安装使用 `fetch_artifact` 得到客户端包，并传 `runtime="node"` 获取清单指定的 Node 制品。从 Node 归档提取指定成员，将客户端的 package/ 解到同一版本目录，按 package.json 的 bin 确定 gemini.js。为普通 gemini 命令创建调用这份 Node 和 JS 的包装器，Unix 设置执行位。

调用 `connection_files`，保留其他设置，在 settings.json 草稿中令 `model.name` 为所选模型，`security.auth.selectedType` 为字面字符串 `${TOKEN_MATRIX_GEMINI_AUTH:-gateway}`。在 .env 草稿保留无关字段，仅保留一次 `GOOGLE_GEMINI_BASE_URL=<绑定网关>` 和 `TOKEN_MATRIX_GEMINI_AUTH=gemini-api-key`，清理冲突的 GEMINI_API_KEY 和 GEMINI_MODEL。验收工具通过 Gemini 自身的凭据后端绑定 Key。原生协议被 Key 分组拒绝时，工具自动按发布清单切换协议，优先尝试本次 Pi 已成功使用的接口。每次均使用普通 Gemini 入口复验。可恢复错误按回执修复，所有授权方案耗尽时报告具体原因。

## 验收

只编辑工具返回的草稿，仅更改当前连接的字段，扩展会和已有用户配置合并。禁止读取、回显或向模型请求密钥正文。使用 `verify_client` 提交实际原生程序路径；对于 npm JS 入口，提交实际 Node 的 program 和包内 script。工具在空项目目录运行普通客户端，核对真实回复；失败时按诊断调整草稿或选择清单内的其他候选并复验。只有工具返回 ready 才算完成。已确认无法继续时，用 setup_failure 报告对应原因。
