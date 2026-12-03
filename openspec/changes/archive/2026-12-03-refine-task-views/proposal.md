# Proposal

## Why

安装中和就绪页脱离了用户刚选择的平台卡片，五个阶段均占用相同空间。就绪后的目录和密钥操作展开时挤在一行，难以辨认。

## What Changes

- 任务页复用配置页的平台封面，优先展示当前阶段和真实下载进度。
- 就绪页突出启动操作，设置展开后分行展示。

## Capabilities

### Modified Capabilities

- `agent-workspace-ui` 增加任务状态展示要求。

## Impact

范围为 Vue 向导的任务展示、样式和回归验证。
