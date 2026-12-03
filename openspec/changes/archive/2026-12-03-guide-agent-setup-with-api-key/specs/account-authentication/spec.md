## ADDED Requirements

### Requirement: API key connection
系统 SHALL 使用 Token Matrix API Key 调用固定 HTTPS 源的 /v1/models，并将本次返回的候选模型交给 Pi 选择。

#### Scenario: Pi 为所选客户端推理选模
- **WHEN** 宿主已用同一把 Key 取得非空模型清单并启动 Pi
- **THEN** 宿主 SHALL 向 Pi 提交目标客户端、连接协议和完整候选清单，由真实 LLM 回复决定客户端模型。Pi 自身的启动模型独立选择。用户无需再次确认。

#### Scenario: Pi 优先使用较新启动模型
- **WHEN** 同一把 Key 可以通过 Pi 支持的协议调用多个候选
- **THEN** 宿主 SHALL 优先按可比较的服务创建时间选新模型。时间不完整时优先保留各系列中数值版本较新的型号。不同系列的版本号独立比较。新旧无法区分时使用能力、协议声明与清单顺序决胜。此排序仅用于启动 Pi。

#### Scenario: Gemini 目标只收到 GPT 候选
- **WHEN** Gemini 客户端的候选列表只有 GPT 型号且没有兼容元数据
- **THEN** 所有候选均可被选中。宿主按返回编号绑定原调用名，实际客户端通过网关完成推理后才能标记就绪。

#### Scenario: 推理失败或回复无效
- **WHEN** Pi 推理失败、超时或未返回清单内的有效编号
- **THEN** 结束本次选模，保留平台选择并允许重试，不猜测默认型号。

#### Scenario: 连接失败
- **WHEN** 服务拒绝 Key、限流、返回畸形清单或网络不可用
- **THEN** 区分凭据、权限、协议与暂时性错误，不以失败响应建立新连接。

### Requirement: API key lifecycle
系统 SHALL 使用独立的系统凭据条目保存通过验证的 Key；重启后在线复验。密钥不得进入模型上下文、前端持久存储、日志、命令行或 IPC 返回值。

#### Scenario: 旧版本升级
- **WHEN** 只有历史 refresh token
- **THEN** 停止旧会话恢复，展示平台选择页，保留工具安装。

#### Scenario: 替换与移除
- **WHEN** 用户更换 Key 或移除本机 Key
- **THEN** 替换时先验证新 Key；成功切换或移除后废弃受影响绑定的旧授权及就绪状态，不修改其他平台绑定的独立密钥。移除不撤销远端 Key。

#### Scenario: 无法安全保存
- **WHEN** 密钥库锁定或写入失败
- **THEN** 保留原有效绑定并报告失败，不回退为明文持久化。

## REMOVED Requirements

### Requirement: Validated authority and transport
**Reason**: 首版直接验证用户已有的模型服务 Key。

**Migration**: 改用 API key connection 和 API key lifecycle。

### Requirement: Password and MFA authentication
**Reason**: 首版直接验证用户已有的模型服务 Key。

**Migration**: 改用 API key connection 和 API key lifecycle。

### Requirement: Private durable session
**Reason**: 首版直接验证用户已有的模型服务 Key。

**Migration**: 改用 API key connection 和 API key lifecycle。

### Requirement: Refresh and session invalidation
**Reason**: 首版直接验证用户已有的模型服务 Key。

**Migration**: 改用 API key connection 和 API key lifecycle。

### Requirement: Honest logout and errors
**Reason**: 首版直接验证用户已有的模型服务 Key。

**Migration**: 改用 API key connection 和 API key lifecycle。
