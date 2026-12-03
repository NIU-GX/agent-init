# Proposal

## Why

页眉的三个外观选项和首屏标题挤占了平台卡片的空间。进入密钥页后平台封面消失，用户需要重新从标题中辨认配置对象。

## What Changes

- 将外观入口压缩为单一图标控件，首次使用跟随系统。
- 首屏直接展示平台卡片，配置页并列呈现所选平台和密钥表单。

## Capabilities

### Modified Capabilities

- `agent-workspace-ui` 明确首屏、配置页与主题入口的展示方式。

## Impact

范围为 Vue 界面、样式与对应的浏览器测试。
