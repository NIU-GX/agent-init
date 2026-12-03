# Spec Delta

## Purpose

为平台账号提供简洁一致的桌面登录与会话反馈，使用户无需手动复制 API Key 即可进入工具管理，同时明确网络异常、会话失效及退出对现有工具连接的影响。

## ADDED Requirements

### Requirement: Password sign in
界面 SHALL 提供账号与密码登录，密码默认隐藏，提交中阻止重复请求，错误保留账号且不得泄露密码或令牌。

#### Scenario: Successful sign in
- **WHEN** 用户提交账号密码且认证服务返回成功
- **THEN** 进入工具首页并展示服务档案加载及本机检测状态

#### Scenario: Authentication rejected
- **WHEN** 认证服务拒绝凭据
- **THEN** 表单显示“账号或密码不正确”，允许重新输入，不自动创建本地登录态

#### Scenario: Network unavailable
- **WHEN** 登录请求超时或无法连接
- **THEN** 显示“暂时无法连接服务，请检查网络后重试”并提供重试和网络设置入口

### Requirement: Session status
界面 SHALL 区分已登录、离线缓存和需要重新登录，离线缓存不得表示服务连接已验证或允许未经授权的新配置变更。

#### Scenario: Session expires
- **WHEN** 会话失效且自动续期失败
- **THEN** 提示重新登录，保留工具与任务的可见状态，暂停需要账号授权的新操作

#### Scenario: Offline with cached inventory
- **WHEN** 服务不可达但存在上次的工具信息
- **THEN** 允许查看信息，标注“上次检测”，不显示实时可用的虚假结论

### Requirement: Sign out impact
界面 SHALL 在退出前说明设备凭据撤销会影响使用平台服务的 CLI，退出不得自动卸载工具或删除原有配置档案。

#### Scenario: Confirm sign out
- **WHEN** 用户确认退出且服务端确认凭据撤销成功
- **THEN** 清理本机应用会话并返回登录页，保留安装及配置恢复记录

#### Scenario: Revocation pending
- **WHEN** 退出时设备凭据撤销失败
- **THEN** 提供重试和“仅退出本机”，后者明确说明远端凭据尚未确认撤销

### Requirement: Demonstration integrity
未接入真实服务的 UI SHALL 持续标注“交互演示”，不得收集真实密码或宣称已完成真实认证。

#### Scenario: Preview login
- **WHEN** 用户进入模拟模式
- **THEN** 显示“请勿输入真实密码”，使用演示账号入口进入，并保持交互演示标识
