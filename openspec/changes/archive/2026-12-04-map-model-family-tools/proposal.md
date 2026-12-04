# Proposal

## Why

模型接口已按 family 声明平台、按 tools 声明客户端。现有实现按模型名称推测，可能把 Codex 安装成 CLI，或将 Antigravity CLI 替换成 Gemini CLI。

## What Changes

连接和安装均从同一份模型记录提取平台与工具。Codex 使用桌面版，其他工具使用 CLI。安装版本、渠道和下载信息继续由 Skill 声明。

## Capabilities

### Modified Capabilities

- `setup-agent`：安装绑定到模型授权的平台、工具和发布目标。
- `agent-workspace-ui`：同一平台支持多个工具时展示各个组合及可用状态。

## Impact

涉及随包模型查询、平台页、Skill 清单、产品身份核验和连接验证。
