# service-profile-ui Specification

## Purpose

提供平台服务与原有服务的可恢复全局切换体验，帮助用户在任意新终端使用已选择的连接，同时明确配置所有权、外部修改、优先级冲突和不同工具的独立状态。

## Requirements

### Requirement: Per-agent service profiles
更多设置中的服务切换弹层 SHALL 按工具展示平台服务、可恢复的原有配置和当前生效档案，首次接管前保留原有配置与必要鉴权状态，不将备份历史混作服务档案。

#### Scenario: Import existing profile
- **WHEN** 用户首次启用已安装工具的平台服务
- **THEN** 先记录原有配置，再提交平台配置；没有已有配置时明确显示“未发现原有配置”

#### Scenario: Different active profiles
- **WHEN** CC 使用平台服务而 Codex 使用原有配置
- **THEN** 两个工具分别显示实际状态，不显示误导性的全局统一当前服务

### Requirement: Global switch and preservation
切换交互 SHALL 明确影响全局 CLI 默认服务，只变更服务所属字段并保留无关用户设置；配置写入完成但尚未验证时不得标记为已就绪。

#### Scenario: Switch service
- **WHEN** 用户确认切换某工具的服务档案
- **THEN** 展示保存、应用、验证状态，提示重启 Agent；成功后说明新终端命令入口的使用方式

#### Scenario: Preserve unrelated settings
- **WHEN** 切换服务时存在 MCP、Hooks 或执行权限设置
- **THEN** 这些设置保持原样，不默认关闭权限保护

#### Scenario: Multiple files fail
- **WHEN** 切换在多文件提交中失败
- **THEN** 展示恢复进度及结果，恢复未完成时标记“需修复”而非显示旧服务可用

### Requirement: Conflict resolution
界面 SHALL 区分外部修改、优先级覆盖和不可解析配置，提供具体原因及安全操作，不静默覆盖外部修改。

#### Scenario: External change detected
- **WHEN** 用户或其他配置工具在读取后修改了配置
- **THEN** 停止旧计划，提示“配置已在其他地方修改”，提供重新读取和取消

#### Scenario: Higher-priority override
- **WHEN** 环境变量、项目配置或托管策略覆盖全局设置
- **THEN** 标注受影响范围及处理方法，不承诺所有终端和项目均已生效

### Requirement: Restore owned changes
界面 SHALL 分别提供切换原有档案和恢复上次修改的入口；恢复操作不得覆盖用户在本应用修改后新增的无关设置。

#### Scenario: Restore conflict
- **WHEN** 待恢复字段已由用户再次修改
- **THEN** 提示冲突并暂停该恢复，允许重新读取，禁止直接整份覆盖备份

### Requirement: Extensible profile details
配置详情 SHALL 支持模型映射、能力参数、版本兼容及多配置文件的可扩展展示，默认不要求用户编辑技术字段，也不得显示明文凭据。

#### Scenario: Service profile changes
- **WHEN** 服务下发新的配置版本
- **THEN** 提供“更新服务配置”操作，现有会话不被静默切换，更新结果按工具独立显示

#### Scenario: Unsupported profile schema
- **WHEN** 客户端不能识别下发配置结构
- **THEN** 保留当前有效配置，提示更新应用，不执行未知配置操作
