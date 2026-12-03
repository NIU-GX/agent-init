## MODIFIED Requirements

### Requirement: Isolated installation and preservation
系统 SHALL 仅在用户明确启动安装或完成安装后将制品写入应用管理目录并注册当前用户的终端命令入口；保留已有 CLI、全局包、配置、凭据及其他 PATH 条目，不请求管理员权限，不要求安装 Node.js。

#### Scenario: Existing incompatible version
- **WHEN** 已有版本不兼容且用户选择安装兼容版本
- **THEN** 保留原版本，将新版本目录注册为当前用户命令入口；命令解析存在更高优先级冲突时明确说明

#### Scenario: Missing tool
- **WHEN** 确认工具未安装且用户启动安装
- **THEN** 仅为所选工具创建任务，检查平台架构，安装后注册入口并提示重新打开终端直接输入工具名

## ADDED Requirements

### Requirement: Native terminal entry
系统 SHALL 自动为应用管理的原生工具配置终端入口，不向新手展示终端类型选择或长路径复制步骤；检测保持只读，入口未注册的已有安装支持完成安装且不重复下载。

#### Scenario: Repair existing managed installation
- **WHEN** 用户对已下载但入口未配置的工具点击完成安装
- **THEN** 复用已有二进制，仅修复命令入口；失败保留工具并提供重试

#### Scenario: Reopen terminal
- **WHEN** 入口配置成功且用户重新打开终端程序
- **THEN** 可输入工具名运行，不要求用户了解 PATH 或 Node.js
