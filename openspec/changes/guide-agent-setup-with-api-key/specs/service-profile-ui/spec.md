## ADDED Requirements

### Requirement: Managed platform connection
应用 SHALL 为每个工具记录选中的网关、模型、版本与凭据引用，仅在应用启动的指定的 CLI 或桌面客户端 中绑定真实凭据。应用展示各工具实际验证状态。

#### Scenario: 已有其他服务
- **WHEN** 用户已有全局 CLI provider 或个人登录
- **THEN** 保留既有设置，由本应用打开的客户端 使用绑定的 Token Matrix 网关及模型。

#### Scenario: 配置提交失败
- **WHEN** 更新本应用档案时写入失败或出现外部修改
- **THEN** 停止提交，恢复可恢复的自有变更，未解决时显示需修复。

#### Scenario: 启动目标不可信
- **WHEN** 检测到来源无法确认的同名可执行文件
- **THEN** 不向其注入密钥，自动准备经过校验的清单指定制品。

## REMOVED Requirements

### Requirement: Per-agent service profiles
**Reason**: 首版准备和切换发生在本应用管理的客户端入口，无需全局服务切换界面。

**Migration**: 以 Managed platform connection 约束每工具的绑定、保护和恢复。

### Requirement: Global switch and preservation
**Reason**: 首版准备和切换发生在本应用管理的客户端入口，无需全局服务切换界面。

**Migration**: 以 Managed platform connection 约束每工具的绑定、保护和恢复。

### Requirement: Conflict resolution
**Reason**: 首版准备和切换发生在本应用管理的客户端入口，无需全局服务切换界面。

**Migration**: 以 Managed platform connection 约束每工具的绑定、保护和恢复。

### Requirement: Restore owned changes
**Reason**: 首版准备和切换发生在本应用管理的客户端入口，无需全局服务切换界面。

**Migration**: 以 Managed platform connection 约束每工具的绑定、保护和恢复。

### Requirement: Extensible profile details
**Reason**: 首版准备和切换发生在本应用管理的客户端入口，无需全局服务切换界面。

**Migration**: 以 Managed platform connection 约束每工具的绑定、保护和恢复。
