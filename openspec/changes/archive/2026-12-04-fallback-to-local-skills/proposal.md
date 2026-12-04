# Proposal

## Why

远程安装服务暂未发布时，已授权用户仍需要使用安装助手。

## What Changes

桌面端优先获取远程 Skill，获取失败后根据已授权的工具使用仓库或安装包内的本地 Skill。补充 Codex Desktop 和 Antigravity CLI 的本地目标。

## Capabilities

### Modified Capabilities

- `setup-agent`：支持本地安装说明及目标清单作为备用来源。

## Impact

影响平台目录、安装准备与桌面资源打包。
