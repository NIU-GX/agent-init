## MODIFIED Requirements

### Requirement: Read-only installation detection
系统 SHALL 只读检测目标产品、形态、安装来源、实际入口及版本，区分检测中、兼容安装、未找到、不兼容及检测失败；不得将超时、权限错误等检测失败当成未安装，也不得在检测时自动安装、升级或修改配置。

#### Scenario: Existing tool found
- **WHEN** 找到兼容的已有工具
- **THEN** 展示真实路径和版本，复用该安装，跳过下载安装

#### Scenario: Detection failed
- **WHEN** 版本查询超时或不可执行
- **THEN** 显示检测失败原因及重试入口，不自动启动安装

#### Scenario: 同品牌两种形态
- **WHEN** 目标为 Desktop 且机器仅装有同品牌 CLI
- **THEN** 按桌面包标识和发布者查询该产品，CLI 不能满足 Desktop 目标；反向检测亦然。

#### Scenario: 终端入口和既有安装
- **WHEN** 已有 npm 命令、官方默认位置的 CLI 或历史受管理版本
- **THEN** 优先识别终端命中的目标，同时能发现未进入 PATH 的已安装目标，区分入口不可见与软件缺失。

### Requirement: Isolated installation and preservation
系统 SHALL 仅在后端确认有效 Key、目标权限与用户安装确认后，以当前用户权限准备指定产品。兼容安装直接复用，低于要求的可信安装 SHALL 在原渠道升级。更新保留全局配置、凭据和原命令或桌面入口。

#### Scenario: Existing incompatible version
- **WHEN** 已有安装低于 Skill 版本要求
- **THEN** 通过原安装渠道自动升级，复查原入口解析的产品与版本，成功后继续配置。

#### Scenario: Missing tool
- **WHEN** 用户确认准备一个尚未安装且已获授权的平台
- **THEN** 检查目标架构和可用制品后只为所选工具启动任务。

#### Scenario: 未授权请求
- **WHEN** 从 IPC 绕开选择页请求安装不在权限清单的工具
- **THEN** 后端拒绝安装，未开始下载或修改宿主机。

#### Scenario: 超出已验证范围或渠道不明
- **WHEN** 已有版本高于支持范围、来源不能确认或渠道不支持自动更新
- **THEN** 显示原因并保留当前安装，禁止自动降级或新增并行副本。

#### Scenario: 首次安装和原入口
- **WHEN** 后端在提交前已确认目标缺失
- **THEN** 通过发布者登记的渠道安装目标，核验 CLI 的终端入口或 Desktop 的注册启动入口。
