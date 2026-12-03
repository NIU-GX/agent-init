## Why
原生工具安装后不能在新终端直接输入 claude，要求用户复制绝对路径不符合新手使用需求。

## What Changes
- 安装流程包含当前用户命令入口注册，已有应用管理安装提供“完成安装”修复入口。
- 去掉终端类型选择和长命令复制，完成后提示重新打开终端输入工具名。
- 不安装 Node.js、不改动 Codex；保留已有 PATH 条目及 CLI 配置。

## Capabilities
### New Capabilities
无。
### Modified Capabilities
- `tool-installation`：允许为原生安装添加用户命令搜索目录，增加终端入口验证。

## Impact
Rust 平台适配、工具网关与界面。Windows 使用当前用户注册表 PATH 和环境变化广播；Unix 为用户 shell 增加受控 PATH 配置。无需管理员权限。
