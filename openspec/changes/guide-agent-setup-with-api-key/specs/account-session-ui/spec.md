## ADDED Requirements

### Requirement: Key onboarding and reconnection
界面 SHALL 在用户选择平台后显示该平台的密钥页，提供鼠标粘贴、密文输入和“开始安装”。提交后自动完成授权检查并准备该平台；支持在设置更换和移除本机 Key。

#### Scenario: 首次使用
- **WHEN** 用户打开桌面应用且没有已验证 Key
- **THEN** 先显示平台卡片，选中后才能粘贴并提交，无需邮箱、验证码或额外确认。

#### Scenario: 离线重启
- **WHEN** 本机有凭据但暂时无法复验
- **THEN** 显示连接待验证及重试；已有安装可见，禁止新准备任务。

#### Scenario: 移除连接
- **WHEN** 用户确认移除本机密钥
- **THEN** 返回平台选择页，说明已有客户端仍保留且后续由本应用启动需要重新连接。

## MODIFIED Requirements

### Requirement: Demonstration integrity
界面 SHALL 只用桌面后端真实连接及任务投影，忽略旧演示标志。

#### Scenario: Preview login
- **WHEN** 存在历史演示标志或旧账号状态
- **THEN** 忽略标志，只通过真实密钥复验或在选择平台后提示输入密钥。

#### Scenario: Browser preview
- **WHEN** 无 Tauri IPC
- **THEN** 提示打开桌面客户端并禁用提交和安装，不模拟成功。

## REMOVED Requirements

### Requirement: Password sign in
**Reason**: 账号会话已由模型服务连接取代。

**Migration**: 使用 Key onboarding and reconnection 提供连接状态与移除反馈。

### Requirement: Session status
**Reason**: 账号会话已由模型服务连接取代。

**Migration**: 使用 Key onboarding and reconnection 提供连接状态与移除反馈。

### Requirement: Sign out impact
**Reason**: 账号会话已由模型服务连接取代。

**Migration**: 使用 Key onboarding and reconnection 提供连接状态与移除反馈。
