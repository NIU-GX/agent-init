# Proposal

## Why

当前主题图标需要展开菜单再选择，密钥移除成功后首页残留提示。桌面密钥粘贴依赖 WebView 剪贴板授权，点击按钮可能无法填入文本。

## What Changes

- 单击图标直接反转当前明暗，首次使用跟随系统。
- 成功移除后直接回到平台卡片。
- 使用桌面原生剪贴板完成鼠标粘贴。

## Capabilities

### Modified Capabilities

- `agent-workspace-ui` 规定直接切换外观的行为。
- `account-session-ui` 明确桌面粘贴和移除后的反馈。

## Impact

涉及主题、密钥表单、Tauri 剪贴板插件和主窗口文本读取权限。
