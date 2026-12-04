# Proposal

## Why

用户在安装包中遇到故障时需要把当时的诊断记录交给支持人员，现有日志仅在开发构建中生成。

## What Changes

- 发布版从启动起写入本机轮转日志。
- 桌面各阶段可发起问题反馈，安装超过十分钟时提示。用户确认后向 Token Matrix 提交宿主环境、安装状态、模型诊断与本次运行日志，并取得反馈编号。

## Capabilities

### Modified Capabilities

- `setup-agent`：支持在发布构建中记录和定位安装诊断。

## Impact

涉及 Rust 诊断和发送命令、桌面界面、同域反馈接收端与部署说明。
