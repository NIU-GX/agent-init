## Why

工作台的工具安装入口仍为占位，无法判断用户已安装的 Claude Code、Codex 是否可复用。需要接入真实检测与安装流程，同时保护用户已有 CLI、配置和凭据。

## What Changes

- 增加 Claude Code、Codex 的只读安装检测，展示路径、版本及可解释的状态；优先复用已有安装。
- 为缺少工具的环境提供应用专属目录安装、真实阶段反馈、取消和失败重试，不覆盖系统已有版本。
- 本次只完成安装层；安装成功显示“已安装，服务未验证”，不宣称完整准备就绪。服务配置、账号凭据接管、实际模型请求及终端启动不在范围内。
- 当前开发机器的 Codex 不参与任何真实安装、升级、卸载、配置写入或运行验证；Codex 分支以替身和隔离目录验证。真实本机验证仅用 Claude，并优先只读复用已有安装。

## Capabilities

### New Capabilities
- `tool-installation`: 工具检测、隔离安装、任务状态、制品校验及现有环境保护。

### Modified Capabilities
无；本次落实现有 `agent-workspace-ui` 的安装子流程，完整准备与服务流程仍为后续工作，不删除或降低已有要求。

## Impact

涉及 `src/App.vue`、新增前端工具网关、Rust 工具安装模块、Tauri 命令权限及相关测试。沿用 Vue 3、Tauri 2 与现有测试工具；不开放任意 shell 执行接口。实际安装仅写入应用管理目录，不修改系统 PATH、CLI 配置或凭据。平台兼容性分别验证，当前 Windows 的 Claude 验证不代表 macOS/Linux 已验证。
