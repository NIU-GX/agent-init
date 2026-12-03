## MODIFIED Requirements

### Requirement: Tool inventory
首屏 SHALL 在输入 Key 前按已验证的服务端 Skill 目录或其本机缓存展示 Codex、Claude、Gemini。点击一个平台直接进入该平台的密钥页，新增目录项沿用此流程。

#### Scenario: Existing installation detected
- **WHEN** 检测到已安装的兼容工具
- **THEN** 显示可复用状态，准备时再检查来源和连接。

#### Scenario: Unsupported existing version
- **WHEN** 已有工具超出 Skill 兼容范围
- **THEN** 在确认前说明将隔离准备兼容版本，保留原有入口。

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
工作台 SHALL 在密钥页以“开始安装”一次提交所选目标与 Key，并简短说明下载、配置及少量模型用量。验证通过后自动准备到终态，中途无需回答问题。

#### Scenario: Start preparation
- **WHEN** 用户为已安装兼容版本的平台确认准备
- **THEN** 复核来源后复用可信安装，继续配置和服务验证。

#### Scenario: Verified readiness
- **WHEN** 使用实际客户端、所选模型和本机绑定完成有效推理
- **THEN** 显示准备好了和开始使用。

#### Scenario: Partial completion
- **WHEN** 制品已安装但网关拒绝模型调用
- **THEN** 显示已安装和连接失败，可从连接阶段重试。

### Requirement: Terminal launch and accessibility
界面 SHALL 提供鼠标可操作的启动入口、可选目录选择与键盘导航。实际启动沿用已验证的工具档案。

#### Scenario: 一键启动
- **WHEN** 用户点击开始使用
- **THEN** 按分发清单直接打开已配置的桌面应用或在系统终端启动 CLI，无需输入命令或再次提供 Key；失败则显示原因与重试。

#### Scenario: Launch fails
- **WHEN** 无法打开终端或启动客户端
- **THEN** 说明原因并提供可点击的重试入口，不把启动失败显示为成功。

#### Scenario: Keyboard operation
- **WHEN** 用户使用键盘操作向导
- **THEN** 可导航、确认和返回，焦点可见，状态有文字提示。
