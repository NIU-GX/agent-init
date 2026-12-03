## MODIFIED Requirements

### Requirement: Tool inventory
首屏 SHALL 在输入 Key 前按已验证的服务端 Skill 目录或其本机缓存展示 Codex、Claude、Gemini。点击一个平台直接进入该平台的密钥页，新增目录项沿用此流程。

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
- **THEN** 显示平台卡片，选择本身不下载或写配置。

#### Scenario: 选择与权限不符
- **WHEN** 用户选择 Codex 后提交一把仅能使用 Claude 的 Key
- **THEN** 保留 Codex 选择并提示更换 Key，不自动切换到 Claude。

### Requirement: Guided preparation
工作台 SHALL 在密钥页以“开始安装”一次提交所选目标与 Key，并简短说明将按需安装或升级、配置及使用少量模型额度。验证通过后自动准备到终态，中途无需回答问题。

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
