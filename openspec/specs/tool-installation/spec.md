# tool-installation Specification

## Purpose

为 Claude Code 和 Codex 提供可信、可恢复的安装能力，通过真实检测优先复用用户已有工具，隔离新增安装与系统环境，并以明确的进度及错误反馈帮助用户判断安装结果，避免将安装成功误报为服务已经可用。

## Requirements

### Requirement: Read-only installation detection
系统 SHALL 只读检测工具路径和版本，区分检测中、兼容安装、未找到、不兼容及检测失败；不得将超时、权限错误等检测失败当成未安装，也不得在检测时自动安装、升级或修改配置。

#### Scenario: Existing tool found
- **WHEN** 找到兼容的已有工具
- **THEN** 展示真实路径和版本，复用该安装，跳过下载安装

#### Scenario: Detection failed
- **WHEN** 版本查询超时或不可执行
- **THEN** 显示检测失败原因及重试入口，不自动启动安装

### Requirement: Isolated installation and preservation
系统 SHALL 仅在用户明确启动安装后将制品写入应用管理目录；保留已有 CLI、全局包、PATH、配置和凭据，安装前说明隔离目录与命令入口，不请求管理员权限。

#### Scenario: Existing incompatible version
- **WHEN** 已有版本不兼容且用户选择安装兼容版本
- **THEN** 在独立目录安装，保留已有版本并展示两个入口的区别，不宣称系统命令已切换

#### Scenario: Missing tool
- **WHEN** 确认工具未安装且用户启动安装
- **THEN** 仅为所选工具创建任务，下载前检查受支持的平台与架构

### Requirement: Verified artifacts and honest progress
系统 SHALL 使用受控官方来源及可信完整性信息，在安装前验证制品身份；展示实际检测、下载、校验、安装和版本验证阶段，仅在总下载量已知时显示百分比。

#### Scenario: Invalid artifact
- **WHEN** 校验失败、来源不可确认或平台不支持
- **THEN** 停止安装并说明原因，不执行未验证内容

#### Scenario: Unknown download length
- **WHEN** 下载响应未提供可信总量
- **THEN** 显示已下载字节与阶段，不模拟百分比

### Requirement: Recoverable per-tool tasks
系统 SHALL 保持每个工具单一变更任务，切换工具后保留进度；支持取消、失败后重试与中断恢复，不将残留文件视为有效安装。

#### Scenario: Switch and retry
- **WHEN** 用户切换工具后返回失败任务并重试
- **THEN** 展示原任务结果并重新检查有效缓存和实际安装状态，不重复启动并行安装

#### Scenario: Cancellation
- **WHEN** 用户在下载或提交阶段取消
- **THEN** 下载可中断，提交阶段先完成提交或回滚并显示正在安全停止，最终清理未完成制品

### Requirement: Installation readiness boundary
系统 SHALL 在路径及版本验证成功后显示“已安装，服务未验证”，不得仅凭安装结果显示“准备好了”；浏览器预览不得执行真实安装或伪造成功。

#### Scenario: Installation succeeds
- **WHEN** 安装后工具版本验证成功但尚未进行服务验证
- **THEN** 保留已安装状态，明确服务配置与验证尚未完成

#### Scenario: Browser preview
- **WHEN** 在普通浏览器访问安装入口
- **THEN** 提示需要桌面客户端并禁用真实安装操作

### Requirement: Protected local validation
本变更的开发验证 MUST 保持当前机器 Codex 的安装、配置、凭据与命令解析原样；真实工具验证仅使用 Claude，Codex 流程使用替身与隔离测试目录，不调用本机 Codex。

#### Scenario: Developer validates installation
- **WHEN** 在当前机器执行验证
- **THEN** 优先对已有 Claude 执行路径和版本检查，不重新安装已有兼容 Claude，不执行任何本机 Codex 命令或写入其目录

#### Scenario: Missing installation branch tested
- **WHEN** 验证 Codex 安装、失败或重试分支
- **THEN** 使用受控替身与隔离目录，不接触真实 Codex 环境
