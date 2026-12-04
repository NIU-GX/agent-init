## Why

先选平台会让用户进入密钥无权使用的客户端。安装和反馈应共用用户已经验证的连接。

## What Changes

- 首次连接后仅展示匹配的平台，重启时复验已保存的密钥。
- Pi 仅用 GPT 推理，将平台匹配的候选交给客户端选模。
- 支持更换密钥及反馈问题多选。

## Capabilities

### Modified Capabilities

- `account-authentication`：全局密钥和两类模型的选择规则。
- `account-session-ui`：连接、重新验证和更换。
- `agent-workspace-ui`：按权限展示平台及启动安装。
- `setup-agent`：安装顺序与反馈鉴权。

## Impact

涉及 Vue 向导、Tauri 凭据与模型发现、Pi 启动脚本及诊断报告。客户端安装制品和升级策略沿用现有实现。
