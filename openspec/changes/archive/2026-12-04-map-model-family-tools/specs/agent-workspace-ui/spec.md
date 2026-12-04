## MODIFIED Requirements

### Requirement: Tool inventory
平台页 SHALL 按当前模型清单声明的 family 与 tools 展示平台和工具组合；为缺少可用 Skill 的工具说明原因，隐藏模型列表。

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
