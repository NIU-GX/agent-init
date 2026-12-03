## Why

Pi 配置成功后，模型在后续工具调用中重复携带配置字段，导致宿主拒绝验证并耗尽纠错次数。

## What Changes

- 按动作传递工具参数，统一配置字段选择的空值语义。
- 用真实 Pi 执行包含上述参数的检查、配置和验证调用。

## Capabilities

### Added Capabilities

### Modified Capabilities

- `setup-agent` 规定安装工具分派操作参数的行为。

## Impact

影响各平台共用的 Pi 扩展和安装链路测试。
