## Why

从助手和新终端启动同一客户端时读取了两套配置。用户希望在助手中配置一次，由 Pi 负责让平时使用的入口也能连接。

## What Changes

- 在三个发布 Skill 中定义用户级配置和默认入口验收，让 Pi 根据实际目标、安装形态和观测选择步骤。
- 扩展 `setup_action`，让 Pi 检查当前实例的用户级连接，选择待合并字段，并用目标客户端验证模型调用。
- 普通 Gemini 入口使用原生协议，凭据由 Gemini 官方后端保存。原生请求被 Key 分组拒绝时显示限制。

## Capabilities

### Modified Capabilities

- `service-profile-ui` 调整用户级连接的所有权与验证条件。
- `setup-agent` 调整 Gemini 原生协议的恢复边界。

## Impact

涉及三个发布 Skill、Pi 安装工具、桌面宿主的凭据绑定和客户端启动入口。新 Desktop 产品按签名清单及已支持的适配能力接入。
