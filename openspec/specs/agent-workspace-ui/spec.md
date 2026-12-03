# agent-workspace-ui Specification

## Purpose

为 Claude Code、Codex 及未来工具提供一致的发现、准备和启动入口，用可解释的状态和可恢复的任务流程屏蔽安装差异，帮助用户判断工具是否真正可以使用。

## Requirements

### Requirement: Tool inventory
工作台 SHALL 初始展示 Claude Code 与 Codex 供选择，首页只显示所选工具的人话准备状态及单一主操作；独立安装、服务与连接状态在详情展示，新增工具不得要求改变用户流程。

#### Scenario: Existing installation detected
- **WHEN** 检测到可复用的兼容安装
- **THEN** 说明已找到工具，主要操作为“一键开始”或“开始使用”，不得默认重新安装

#### Scenario: Unsupported existing version
- **WHEN** 检测到不兼容版本
- **THEN** 通过“一键开始”准备兼容版本，在确认与详情说明保留原版本并检查新终端命令解析结果

#### Scenario: Detection has not completed
- **WHEN** 首次进入工具首页且检测未完成
- **THEN** 显示“正在检测”，不得暂时显示“未安装”诱导重复安装

### Requirement: Guided preparation
工作台 SHALL 提供安装并启用服务的单一主操作，自动展示检测、下载、安装、配置、验证阶段；有兼容安装时跳过下载与安装。

#### Scenario: Start preparation
- **WHEN** 用户点击“一键开始”
- **THEN** 展示首次全局配置影响说明，确认后进入任务并阻止同一工具的重复变更

#### Scenario: Verified readiness
- **WHEN** 安装、命令解析、配置和实际 Agent 服务验证全部成功
- **THEN** 显示“准备好了”，在详情提示新终端运行对应命令即可使用，主要操作变为“开始使用”

#### Scenario: Partial completion
- **WHEN** 安装成功但配置或验证失败
- **THEN** 保留“已安装”状态，区分“未验证”与“需修复”，重试从相应阶段开始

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
界面 SHALL 提供项目目录选择和系统终端启动入口，支持键盘、可见焦点及文字状态，不使用颜色作为唯一提示。

#### Scenario: Launch fails
- **WHEN** 系统终端无法打开
- **THEN** 显示原因并提供重试和复制启动命令，不把复制命令标记为启动成功

#### Scenario: Keyboard operation
- **WHEN** 用户仅使用键盘操作工具卡片和任务详情
- **THEN** 可完成导航、确认及返回，弹层关闭后焦点返回原触发控件
