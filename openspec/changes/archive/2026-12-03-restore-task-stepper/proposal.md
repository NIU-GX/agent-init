# Proposal

## Why

安装页的分段条仅显示序号，无法直接看出上一步和下一步是什么。用户更喜欢先前带名称的圆点步骤条，希望在现在的平台卡片中恢复这一形式。

## What Changes

- 将安装阶段恢复为带名称的五个圆形节点。
- 将阶段导航与实际字节下载进度分开展示。

## Capabilities

### Modified Capabilities

- `agent-workspace-ui` 明确安装阶段的呈现方式。

## Impact

改动限于任务页布局、样式及向导测试。
