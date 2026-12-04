# account-session-ui Specification

## Purpose

为平台账号提供简洁一致的桌面登录与会话反馈，使用户无需手动复制 API Key 即可进入工具管理，同时明确网络异常、会话失效及退出对现有工具连接的影响。

## Requirements

### Requirement: Demonstration integrity
界面 SHALL 只用桌面后端真实连接及任务投影，忽略旧演示标志。

#### Scenario: Preview login
- **WHEN** 存在历史演示标志或旧账号状态
- **THEN** 忽略标志，只通过真实密钥复验或在首页提示输入密钥。

#### Scenario: Browser preview
- **WHEN** 无 Tauri IPC
- **THEN** 提示打开桌面客户端并禁用提交和安装，不模拟成功。

### Requirement: Key onboarding and reconnection
界面 SHALL 先通过密文输入或粘贴连接 Token Matrix，随后按权限显示平台；重启时复验保存的 Key，提供更换入口。

#### Scenario: 首次使用
- **WHEN** 用户打开桌面应用且没有已验证 Key
- **THEN** 先显示密钥页，验证通过后展示平台，无需邮箱、验证码或额外确认。

#### Scenario: 离线重启
- **WHEN** 本机有凭据但暂时无法复验
- **THEN** 显示连接待验证及重试；可改用新密钥，禁止新准备任务。

#### Scenario: 移除连接
- **WHEN** 用户确认移除本机密钥
- **THEN** 返回平台选择页，首页不展示移除成功文案。

#### Scenario: 点击粘贴
- **WHEN** 用户在桌面密钥页点击粘贴
- **THEN** 读取系统剪贴板文本并填入密文输入框；读取失败或内容为空时保留原输入。
