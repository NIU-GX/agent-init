---
name: setup-codex
description: 用户在安装助手中选择 Codex 并提交 Token Matrix API Key 后，按发布者指定的 CLI 或桌面客户端执行检测、安装、凭据绑定和实际连接验证。
---

# 准备 Codex 客户端

## 准备客户端

任务上下文里的 `target` 是本机对应的发布记录，`root` 是应用数据目录。调用 `setup_progress` 报告实际阶段。用 `run_command` 执行本机命令，Windows 使用 PowerShell，macOS 和 Linux 使用 sh。只处理用户选定的产品、安装渠道和连接。

1. 用 `Get-Command -All` 或 `command -v` 查找普通入口，解析链接或 npm 包装器，读取包标识并运行 `--version`。同时检查 npm 全局前缀、用户的 `.local/bin`、本应用的 `root/bin` 和历史 `root/clients` 安装记录。识别 CLI 与 Desktop。路径冲突、权限错误、来源不明、版本过高均应停止，保留原安装。
2. 兼容时报告 `preparation=reuse` 并复用原入口。版本偏低时报告 `upgrade`，仅沿 `target.lifecycle.channels` 允许的原渠道升级到目标版本。对于 npm，核对 `npm ls --global --long --json` 的官方包和原 prefix，再用该 prefix 安装精确版本并复核相同入口。受管理安装在相邻的新版本目录完成准备，核实后原子切换普通入口。重试时重新检测，清理本次未完成的暂存。
3. 确认缺失后报告 `install`。通过 `fetch_artifact` 获取已核对 SHA-256 的本机制品。解包到 `root/pi-clients/<平台>/<版本>` 的同卷暂存目录；只取清单声明的成员，拒绝越界路径、特殊文件和链接。先核对版本，再发布目录。创建用户可直接调用的原命令，复用已在 PATH 的用户 bin 目录；如需添加本应用的 bin，只合并当前用户 PATH，保留既有值。不要覆盖其他工具的同名入口。
4. 对 Desktop 目标，按清单限定的 OS 包管理器核对包标识、发布者、应用标识和实际可执行文件，通过原系统渠道安装或升级。CLI 和桌面入口分别核对。

## 平台操作

Codex CLI 的 npm 包是 `@openai/codex`，其 JS 启动入口由 package.json 的 bin 指定。发布制品采用 `extractExecutable`，通过系统 tar 取出 `artifact.install.member` 指定的成员，作为 codex 或 codex.exe 安装，Unix 设置执行位。

调用 `connection_files` 后编辑其 config.toml 草稿。保留其他设置，在顶层设置 `model` 为选定候选，`model_provider = "token_matrix"`。合并 `model_providers.token_matrix`，设置 name 为 Token Matrix、base_url 为绑定网关的 /v1、wire_api 为 responses。在该 provider 的 auth 表中将 command 设为返回的 helper 绝对路径，args 为 `["--client-credential", "codex"]`。清理该 provider 内冲突的 env_key、experimental_bearer_token、requires_openai_auth、http_headers、env_http_headers 和 aws。

## 验收

只编辑工具返回的草稿，仅更改当前连接的字段，扩展会和已有用户配置合并。禁止读取、回显或向模型请求密钥正文。使用 `verify_client` 提交实际原生程序路径；对于 npm JS 入口，提交实际 Node 的 program 和包内 script。工具在空项目目录运行普通客户端，核对真实回复；失败时按诊断调整草稿或选择清单内的其他候选并复验。只有工具返回 ready 才算完成。已确认无法继续时，用 setup_failure 报告对应原因。
