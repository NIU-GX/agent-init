## MODIFIED Requirements

### Requirement: Isolated installation and preservation
系统 SHALL 仅在后端确认有效 Key、目标权限与用户安装确认后，以当前用户权限下载到应用管理目录，保留已有 CLI、全局配置、凭据及 PATH。

#### Scenario: Existing incompatible version
- **WHEN** 已有安装与 Skill 不兼容
- **THEN** 隔离安装发布负责人指定的兼容版本并为应用入口绑定其路径。

#### Scenario: Missing tool
- **WHEN** 用户确认准备一个尚未安装且已获授权的平台
- **THEN** 检查目标架构和可用制品后只为所选工具启动任务。

#### Scenario: 未授权请求
- **WHEN** 从 IPC 绕开选择页请求安装不在权限清单的工具
- **THEN** 后端拒绝安装，未开始下载或修改宿主机。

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

### Requirement: Installation readiness boundary
系统 SHALL 分别记录安装与连接结果，只在指定的 CLI 或桌面程序 完成受控的真实模型请求后标为就绪。

#### Scenario: Installation succeeds
- **WHEN** 检测到有效工具版本或完成制品安装
- **THEN** 继续配置和验证，不能仅依据版本或模型清单显示就绪。

#### Scenario: Browser preview
- **WHEN** 用户从普通网页访问准备入口
- **THEN** 禁用宿主操作并提示使用桌面客户端。
