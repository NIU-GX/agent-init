---
name: setup-antigravity
description: 为当前用户准备官方 Antigravity CLI（agy），按选中的 Gemini 模型配置 Token Matrix 连接并验证实际回复。
---

# 准备 Antigravity CLI

使用任务上下文中的 `target` 确认操作系统、架构、版本和制品。`root` 是安装助手的数据目录。Antigravity CLI 的普通入口在 Windows 为 `agy.exe`，在 macOS 和 Linux 为 `agy`。

## 检测与安装

1. 通过 `setup_progress` 报告 `detect`。使用 `run_command` 查找 PATH 和用户安装目录中的 agy，包括 `~/.local/bin`、`root/bin` 以及 `root/pi-clients/antigravity`。解析符号链接或包装器，确定实际原生可执行文件。Windows 用 `Get-Command agy.exe -All` 查找原生程序。Unix 用 `command -v`。若存在多个相互冲突的入口或无法核实来源，报告 `unknownSource` 并保留原安装。
2. 对已有入口，按清单制品核对实际程序内容后运行 `--version`。Windows 可直接比较可执行文件的 SHA-256；macOS 和 Linux 与已校验压缩包中的 `antigravity` 成员比较。兼容版本报告 `preparation=reuse`。高于上限时报告 `versionTooNew`。已有低版本仅在能根据本应用此前记录核实该安装和原渠道时升级，并报告 `upgrade`；来源不明或没有适用升级渠道时保留原安装并报告原因。
3. 确认缺失时报告 `preparation=install`。用 `fetch_artifact` 获取并校验本机目标的制品。Windows 按 `copyExecutable` 复制为 `agy.exe`。macOS 和 Linux 按 `extractExecutable` 仅提取 `target.artifact.install.member` 指定的普通文件，命名为 `agy` 并设置执行位。Linux 清单提供 glibc 发行版，musl 环境应报告当前目标不可用。
4. 在 `root/pi-clients/antigravity` 的同卷暂存目录准备文件，核对 `--version` 后再切换到目标版本目录。将原生程序所在目录接入用户 PATH，或在已有用户命令目录建立指向它的符号链接。遇到旧版 Token Matrix 启动脚本时，先定位其指向的原生程序并核对摘要；验证工具会在成功后迁移带标记的旧入口。失败时清理本次暂存文件。需要更换既有受管版本时，保留旧入口直到新版本可正常调用。

## 连接与验证

1. 报告 `configure`，调用 `connection_files` 获取 `settings.json` 草稿。保留草稿中的 `"modelProvider": "gemini"`。验证工具会把这个字段合并至当前用户的 `~/.gemini/antigravity-cli/settings.json`。
2. 报告 `verify`，向 `verify_client` 提供核实过的原生程序绝对路径。工具使用本次绑定的服务根地址作为 `GOOGLE_GEMINI_BASE_URL`，从绑定凭据提供 `GEMINI_API_KEY`，以 `agy --model gemini-api://<模型调用名>` 验证真实回复。切换候选模型时传 `candidate`。勿用命令读取密钥、把密钥写入草稿或创建 agy 启动脚本。
3. 收到 `ready` 后告知用户本次验证的模型调用名。Windows 使用当前用户的环境变量，需退出并重新打开终端应用。macOS 和 Linux 在用户专属文件中保存环境值，由当前 Bash、Zsh、Fish 或 sh 的启动文件加载，新终端即可使用。上述变量也对从新终端启动的其他程序可见。
4. 普通终端可以输入 `agy` 启动原生程序。要使用刚验证的模型，请给出带实际调用名的 `agy --model gemini-api://<模型调用名>`。若工具报告冲突或验证失败，报告具体原因。
