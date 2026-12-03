# agent-workspace-ui Specification

## Purpose

为 Claude Code、Codex 及未来工具提供一致的发现、准备和启动入口，用可解释的状态和可恢复的任务流程屏蔽安装差异，帮助用户判断工具是否真正可以使用。

## Requirements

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

### Requirement: Recoverable download feedback
任务界面 SHALL 展示真实阶段与下载量；仅在总量可用时展示下载百分比，并区分自动重试、换源、等待网络与用户取消。

#### Scenario: Source temporarily unavailable
- **WHEN** 下载源超时且存在可信备用源
- **THEN** 显示“正在切换下载线路”，保留可验证缓存，按下载器能力续传或重新下载

#### Scenario: Download cannot resume
- **WHEN** 源不支持续传或文件身份已变化
- **THEN** 显示“需要重新下载”，不得将不一致片段拼接后安装

#### Scenario: Checksum failed
- **WHEN** 下载制品校验失败
- **THEN** 不进入安装阶段，丢弃无效制品并提供重新下载入口

### Requirement: Task continuity
界面 SHALL 在工具切换后保留任务，默认展示内联进度，并在可选详情中提供取消反馈，在不可安全中断阶段说明等待原因。

#### Scenario: Navigate during task
- **WHEN** 用户切换到其他工具再返回
- **THEN** 同一任务状态和进度保持一致，不创建新任务

#### Scenario: Cancel while applying configuration
- **WHEN** 用户在配置提交期间请求取消
- **THEN** 显示“正在安全停止”，待提交或回滚完成后才显示最终状态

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

### Requirement: 简洁的安装向导
向导 SHALL 按当前任务呈现平台选择、密钥输入、安装进度或启动操作，并按需展示目录和密钥管理选项。

#### Scenario: 选择与启动
- **WHEN** 用户进入平台选择或就绪页
- **THEN** 首屏直接展示可选平台，省略选择标题；就绪页突出开始使用，用户可展开设置选择目录、更换或移除密钥。

#### Scenario: 平台卡片
- **WHEN** 向导展示平台目录
- **THEN** 默认桌面窗口并排展示三个带封面和名称的独立平台卡片，整卡可用鼠标或键盘选择；缩窄窗口时卡片自动换行。

#### Scenario: 配置所选平台
- **WHEN** 用户打开平台密钥页
- **THEN** 界面展示所选平台及其封面或通用标识，密钥输入、用量提示与安装操作集中展示，在窄窗口可访问。

### Requirement: 异步操作反馈
向导 SHALL 在等待宿主和任务运行期间显示与操作对应的文字和加载标记，结束后撤下标记，并尊重减少动态效果偏好。

#### Scenario: 读取与提交
- **WHEN** 正在读取目录、读取所选平台状态或提交密钥
- **THEN** 提示当前操作，阻止冲突的重复提交；切换平台后只显示当前平台的结果。

#### Scenario: 安装与恢复
- **WHEN** 宿主报告任务正在运行或返回失败、取消、完成状态
- **THEN** 只有进行中的阶段显示加载标记；终态显示相应结果和可用操作。

### Requirement: 桌面外观模式
向导 SHALL 默认跟随系统，点击单个外观按钮直接反转当前明暗并记住偏好。

#### Scenario: 首次打开与系统切换
- **WHEN** 用户尚未选择模式或已切回系统当前外观
- **THEN** 界面随系统明暗更新。

#### Scenario: 手动切换
- **WHEN** 用户点击主题按钮
- **THEN** 立即切换到相反颜色，保留输入及任务进度，切回系统当前颜色时恢复跟随系统。

### Requirement: 安装任务展示
向导 SHALL 在安装和就绪时延续所选平台的封面或通用标识，以当前任务状态组织进度和操作。

#### Scenario: 任务正在进行
- **WHEN** 后端报告任务阶段及状态
- **THEN** 步骤条始终按「检查设备、下载安装包、安装客户端、配置密钥、验证连接」显示五个节点。复用已有客户端时保留跳过的节点，升级时高亮安装节点。正文展示实际动作、宿主反馈和可用下载量。

#### Scenario: 任务就绪
- **WHEN** 后端确认准备完成
- **THEN** 界面突出启动按钮；用户可展开设置，分别操作项目目录、更换密钥或移除密钥。
