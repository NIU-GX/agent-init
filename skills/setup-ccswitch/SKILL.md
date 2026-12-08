---
name: setup-ccswitch
description: 检测、安装和验证 CC Switch 的程序入口。
---

# 安装 CC Switch

用 read 读取 setup-context.json。按本机系统和架构检测、复用或安装下列程序。用 setup_progress 报告 detect、download、install、verify，run_command 指明 purpose。每次使用临时目录暂存，核实制品来源和摘要后安装，保留未知同名程序。用户配置、凭据、备份、还原和供应商切换全部由 CC Switch 管理。禁止读取密钥，禁止编辑 Agent 配置和用户凭据。

核实装好的实际可执行文件及版本，在工作目录写 skill-result.json，包含 challenge 原值、program（原生可执行文件的绝对路径）、version 和 model（Agent 从 candidates 的 model 中选择兼容的首选旗舰，桌面组件留空）。优先找原生可执行文件；仅官方 npm JavaScript 入口使用实际 Node 绝对路径作为 program，另加 script 字段为包内入口绝对路径。请保证普通终端和 Orca 都能通过 PATH 找到 Agent。无法完成时用 setup_failure 提交具体错误码。

从指定仓库的 GitHub Releases API 读取目标版本的 release，匹配当前 OS/CPU 的官方制品和 sha256 digest，按 digest 校验下载内容。在已装版本满足最低要求时核实包来源并复用；需要更新时使用原安装渠道。Windows 安装后从注册信息和应用目录核对真实 exe。macOS 核对签名和 bundle 标识，回执为 .app 包内真正的可执行文件。Linux 优先使用已注册的系统安装，否则将已校验的 AppImage 安装到用户应用目录并设置执行位。仅回传实际 GUI 入口，禁止返回安装器、快捷方式或 shell。
官方仓库为 farion1231/cc-switch。从 setup-context.json 的 minimumVersion 读取最低版本，无版本上限。已安装且达标时直接复用，禁止降级。低于最低版本时从原渠道升级并重新读取实际产品版本，仍过低则报告 upgradeRequired；无法读取则报告 clientVersionFailed。回执 version 写入核实过的产品语义版本（如 1.2.3），不可用下载标签代替实测版本。Windows 选择对应架构的 MSI，macOS 使用官方 DMG。Linux 使用 AppImage 时可由本助手直接将 ccswitch:// 链接作为参数传入，无需注册系统协议。
