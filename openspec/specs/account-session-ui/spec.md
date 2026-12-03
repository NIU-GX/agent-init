# account-session-ui Specification

## Purpose

为平台账号提供简洁一致的桌面登录与会话反馈，使用户无需手动复制 API Key 即可进入工具管理，同时明确网络异常、会话失效及退出对现有工具连接的影响。

## Requirements

### Requirement: Password sign in
界面 SHALL 提供邮箱与密码真实登录，密码默认隐藏，提交中阻止重复请求，错误保留账号且不得泄露密码或令牌。真实模式 SHALL 通过桌面认证服务验证，不使用演示账号或存储标志判断成功。

#### Scenario: Successful sign in
- **WHEN** 用户提交邮箱密码且认证服务完成 token 和当前用户校验
- **THEN** 进入工具首页，展示账号已登录；未接入的工具安装与服务配置显示“暂未接入”并禁用操作，不生成模拟状态

#### Scenario: Authentication rejected
- **WHEN** 认证服务拒绝凭据
- **THEN** 表单显示“账号或密码不正确”，允许重新输入，不自动创建本地登录态

#### Scenario: Network unavailable
- **WHEN** 登录请求超时或无法连接
- **THEN** 显示“暂时无法连接服务，请检查网络后重试”并提供重试和网络设置入口；网络设置说明检查系统网络，不提供无实际效果的代理表单

#### Scenario: MFA prompt
- **WHEN** 认证服务要求 MFA
- **THEN** 显示六位验证码输入、验证和取消入口，清空密码，验证期间阻止重复提交，不进入已登录首页

### Requirement: Session status
界面 SHALL 区分已登录、离线缓存和需要重新登录，离线缓存不得表示服务连接已验证或允许未经授权的新配置变更。

#### Scenario: Session expires
- **WHEN** 会话失效且自动续期失败
- **THEN** 提示重新登录，保留工具与任务的可见状态，暂停需要账号授权的新操作

#### Scenario: Offline with cached inventory
- **WHEN** 服务不可达但存在上次的工具信息
- **THEN** 允许查看信息，标注“上次检测”，不显示实时可用的虚假结论

### Requirement: Sign out impact
界面 SHALL 在退出前说明本次清理应用会话、远端撤销可能无法确认且不处理 CLI 设备凭据；退出不得自动卸载工具或删除原有配置档案。退出确认后 SHALL 先清理本机凭据再尝试远端退出。

#### Scenario: Confirm sign out
- **WHEN** 用户确认退出
- **THEN** 清理本机应用会话并返回登录页，保留安装及配置恢复记录，显示远端撤销的实际确认状态

#### Scenario: Revocation pending
- **WHEN** 远端请求失败或只返回普通 success
- **THEN** 明确显示“已退出本机，远端撤销未确认”，不保持已登录状态，不宣称设备凭据已撤销

### Requirement: Demonstration integrity
产品 SHALL 移除演示模式、演示登录入口、场景切换及模拟任务，仅允许通过真实认证进入首页；未接入功能 SHALL 明确不可用，不显示模拟成功或伪造安装、配置和连接状态。测试 mock 仅用于测试，不进入产品入口。

#### Scenario: Preview login
- **WHEN** 用户曾保存演示会话标志后重新打开应用
- **THEN** 忽略该标志，仅通过安全存储恢复真实会话或显示真实账号登录表单

#### Scenario: Browser preview
- **WHEN** 在没有 Tauri IPC 的浏览器中打开应用
- **THEN** 提示使用桌面客户端并禁用登录，不提供演示入口，不回退为认证成功
