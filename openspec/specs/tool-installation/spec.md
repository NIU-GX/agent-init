# tool-installation Specification

## Purpose

为 Claude Code 和 Codex 提供可信、可恢复的安装能力，通过真实检测优先复用用户已有工具，隔离新增安装与系统环境，并以明确的进度及错误反馈帮助用户判断安装结果，避免将安装成功误报为服务已经可用。

## Requirements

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

### Requirement: Verified artifacts and honest progress
系统 SHALL 从发布负责人为当前平台、系统与架构登记的稳定主链接或同制品备用链接下载，校验制品身份和摘要后方可安装。下载链接、重定向和重试均受当前发布记录约束；仅总量已知时展示百分比。

#### Scenario: Invalid artifact
- **WHEN** 制品摘要不符或重定向到未登记目的地
- **THEN** 拒绝执行，且不会搜索其他来源。

#### Scenario: Unknown download length
- **WHEN** 下载响应未提供可信总量
- **THEN** 显示已下载量与当前阶段。

#### Scenario: 无备用链接
- **WHEN** 唯一登记的链接在重试后仍不可访问且无有效缓存
- **THEN** 保留进度并显示重试入口，不切换客户端形态或访问未登记来源。

### Requirement: Recoverable per-tool tasks
系统 SHALL 保持每个工具单一变更任务，切换工具后保留进度；支持取消、失败后重试与中断恢复，不将残留文件视为有效安装。

#### Scenario: Switch and retry
- **WHEN** 用户切换工具后返回失败任务并重试
- **THEN** 展示原任务结果并重新检查有效缓存和实际安装状态，不重复启动并行安装

#### Scenario: Cancellation
- **WHEN** 用户在下载或提交阶段取消
- **THEN** 下载可中断，提交阶段先完成提交或回滚并显示正在安全停止，最终清理未完成制品

### Requirement: Installation readiness boundary
系统 SHALL 分别记录安装与连接结果，只在指定的 CLI 或桌面程序 完成受控的真实模型请求后标为就绪。

#### Scenario: Installation succeeds
- **WHEN** 检测到有效工具版本或完成制品安装
- **THEN** 继续配置和验证，不能仅依据版本或模型清单显示就绪。

#### Scenario: Browser preview
- **WHEN** 用户从普通网页访问准备入口
- **THEN** 禁用宿主操作并提示使用桌面客户端。

### Requirement: Protected local validation
本变更的开发验证 MUST 保持当前机器 Codex 的安装、配置、凭据与命令解析原样；真实工具验证仅使用 Claude，Codex 流程使用替身与隔离测试目录，不调用本机 Codex。

#### Scenario: Developer validates installation
- **WHEN** 在当前机器执行验证
- **THEN** 优先对已有 Claude 执行路径和版本检查，不重新安装已有兼容 Claude，不执行任何本机 Codex 命令或写入其目录

#### Scenario: Missing installation branch tested
- **WHEN** 验证 Codex 安装、失败或重试分支
- **THEN** 使用受控替身与隔离目录，不接触真实 Codex 环境
