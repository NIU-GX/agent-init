## MODIFIED Requirements

### Requirement: Tool inventory
平台页 SHALL 仅展示当前模型清单与 Skill 目录匹配的平台，隐藏模型列表。

#### Scenario: Existing installation detected
- **WHEN** 检测到已安装的兼容工具
- **THEN** 显示可复用状态，准备时再检查来源和连接。

#### Scenario: Unsupported existing version
- **WHEN** 已有工具超出 Skill 兼容范围
- **THEN** 在准备页说明旧版本将沿原渠道自动升级；高于支持范围时说明原因。

#### Scenario: Detection has not completed
- **WHEN** 本机状态仍在检测
- **THEN** 显示正在检查，不把未知状态显示为未安装。

#### Scenario: 未提供密钥
- **WHEN** 用户首次打开应用且未提供 Key
- **THEN** 先输入密钥；连接成功前不展示平台卡片。

#### Scenario: 选择与权限不符
- **WHEN** 用户提交一把仅能使用 Claude 的 Key
- **THEN** 平台目录仅显示 Claude。

### Requirement: Guided preparation
工作台 SHALL 在平台详情页以“开始安装”提交所选目标并复用全局密钥，并简短说明将按需安装或升级、配置及使用少量模型额度。验证通过后自动准备到终态，中途无需回答问题。

#### Scenario: Start preparation
- **WHEN** 用户为已安装兼容版本的平台确认准备
- **THEN** 复核来源后复用可信安装，继续配置和服务验证。

#### Scenario: Verified readiness
- **WHEN** 使用实际客户端、所选模型和本机绑定完成有效推理
- **THEN** 显示准备好了和开始使用。

#### Scenario: Partial completion
- **WHEN** 制品已安装但网关拒绝模型调用
- **THEN** 显示已安装和连接失败，可从连接阶段重试。

#### Scenario: 升级与系统阻碍
- **WHEN** 旧版 CLI 或 Desktop 需要升级
- **THEN** 显示升级阶段，成功后自动继续；系统需要授权或关闭占用中的程序时显示具体要求，保留可重试状态。

### Requirement: 简洁的安装向导
向导 SHALL 按当前任务呈现密钥连接、平台选择、安装进度或启动操作，并按需展示目录和密钥管理选项。

#### Scenario: 选择与启动
- **WHEN** 用户进入平台选择或就绪页
- **THEN** 连接后直接展示可选平台，省略选择标题；就绪页突出开始使用，用户可展开设置选择目录、更换或移除密钥。

#### Scenario: 平台卡片
- **WHEN** 向导展示平台目录
- **THEN** 默认桌面窗口按当前授权展示带封面和名称的独立平台卡片，整卡可用鼠标或键盘选择；缩窄窗口时卡片自动换行。

#### Scenario: 配置所选平台
- **WHEN** 用户打开平台详情页
- **THEN** 界面展示所选平台及其封面或通用标识，用量提示与安装操作集中展示，在窄窗口可访问。
