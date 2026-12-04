## MODIFIED Requirements

### Requirement: Publisher-controlled client selection

系统 SHALL 依据同一模型记录的 `family` 和 `tools` 建立模型、平台和工具映射；用户选择的工具为 Codex 时安装 Desktop，其他工具安装 CLI。宿主 SHALL 仅采用该工具 Skill 中与本机系统、架构匹配的产品、版本和下载信息。

#### Scenario: 选择平台支持的工具
- **WHEN** 平台下的不同模型声明不同工具，用户在页面选择其中一个
- **THEN** 安装前重新检查权限，只将同时属于所选平台并支持所选工具的通用文本模型作为该工具的候选。

#### Scenario: 分系统发布桌面或 CLI
- **WHEN** 模型接口返回 Codex、Claude Code 或 Antigravity CLI
- **THEN** 分别绑定 Codex Desktop、Claude Code CLI、Antigravity CLI；缺失对应发布目标时显示不可用，禁止替换成其他产品。

#### Scenario: 指定客户端不能自动配置
- **WHEN** 指定产品未提供可用的 Key 接入或启动验证方式
- **THEN** 标记该条目待适配，不自动更换产品或宣称已可使用。

### Requirement: Server-hosted skill updates

系统 SHALL 使用当前连接的 Bearer Key，对 Token Matrix 固定源执行 GET。GPT 家族使用 `/v1/setup/chatgpt`，Claude 使用 `/v1/setup/claude`，Gemini 使用 `/v1/setup/gemini`。服务提供包含 Markdown 和 JSON 文本的字符串。客户端 SHALL 在运行时独立解析安装说明与目标清单，并保持请求凭据限于该源。

#### Scenario: 发布新版本
- **WHEN** 用户选择已授权的平台工具并开始安装
- **THEN** 系统使用对应家族接口的当期安装说明与匹配系统、架构、工具、形态的目标，运行中的任务继续使用已绑定的版本。

#### Scenario: 更新失败与首次离线
- **WHEN** 模型清单可读，某个 Skill 接口返回 404、不可达或其内容无法解析
- **THEN** 界面展示该工具及安装不可用原因，其他家族仍可独立读取，禁止通过旧缓存或本地样例安装。

#### Scenario: 负责人撤回有问题的版本
- **WHEN** 负责人从服务接口撤回某平台或某一系统的工具发布目标
- **THEN** 新任务依据当期响应重新判定是否可安装，不能绕过已知的撤回决定。

### Requirement: Local setup diagnostics

开发和发布构建 SHALL 从启动起在应用数据目录记录安装步骤、结果与失败原因，当前文件上限为 128 KiB，保留一份轮转备份。开发构建同时写入开发终端。日志不得包含密钥、请求头、完整下载链接或原始服务响应。用户 SHALL 能从桌面界面定位当前日志并自行分享。

#### Scenario: 安装信息无法加载
- **WHEN** Skill 接口未发布、访问失败或返回内容无法解析
- **THEN** 日志可区分 HTTP 状态、网络错误或内容错误，只记录实际执行的阶段。

#### Scenario: 模型列表请求超时
- **WHEN** 模型列表请求在响应头到达之前或读取响应体时失败
- **THEN** 开发日志 SHALL 通过请求编号关联实际耗时、超时预算、连接器观测、HTTP 状态及已读字节数。存在底层 I/O 或证书错误时记录脱敏分类，未观测到的阶段不得推断为根因。

#### Scenario: Pi 模型推理被拒或重试
- **WHEN** 宿主选择 Pi 启动模型并观察到推理与自动重试事件
- **THEN** 日志 SHALL 记录启动模型调用名、协议来源、排序依据、已观察到的轮次与耗时、重试延时和受控错误线索。只有 429 线索时不得断言额度耗尽。客户端选模成功时单独记录其调用名。疑似凭据或不安全的名称须隐藏。

#### Scenario: 用户反馈发布版问题
- **WHEN** 用户在平台选择或安装过程中打开“问题反馈”
- **THEN** 应用 SHALL 展示本机日志位置与发送内容，用户确认后向 Token Matrix 提交宿主系统、架构、版本、安装状态、模型和本次运行诊断，成功后获得反馈编号。v1 保留 `platform` 表示工具 ID，增加可省略的 `family` 表示平台。任务和模型按两者共同关联。反馈表单允许多选问题类型，直接使用向导保存的密钥，无需再输入。密钥仅通过同域 HTTPS Bearer 鉴权交付，服务端保存其指纹。

#### Scenario: 安装等待超过十分钟
- **WHEN** 从开始安装或重试起已等待十分钟且尚未结束
- **THEN** 界面 SHALL 提示可以发送反馈，继续原任务，等待用户主动发送。

#### Scenario: 接收失败
- **WHEN** 用户取消、鉴权失败或服务不可达
- **THEN** 应用 SHALL 保留安装进度，允许用户查看本机日志或重新发送，只有服务确认存储后呈现编号。

## REMOVED Requirements

### Requirement: 桌面开发读取本地 Skill
**Reason**: 桌面开发与发布包均从固定的同域接口获取当前 Skill。
**Migration**: 无需在 GitHub 或本机构建环境设置索引地址、公钥或签名。
