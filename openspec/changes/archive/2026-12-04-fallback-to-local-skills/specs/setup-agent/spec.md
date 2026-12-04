## MODIFIED Requirements

### Requirement: Server-hosted skill updates
系统 SHALL 使用当前连接的 Bearer Key，对 Token Matrix 固定源执行 GET。GPT 家族使用 `/v1/setup/chatgpt`，Claude 使用 `/v1/setup/claude`，Gemini 使用 `/v1/setup/gemini`。服务提供包含 Markdown 和 JSON 文本的字符串。客户端 SHALL 在运行时独立解析安装说明与目标清单，并保持请求凭据限于该源。

#### Scenario: 发布新版本
- **WHEN** 用户选择已授权的平台工具并开始安装
- **THEN** 系统使用对应家族接口的当期安装说明与匹配系统、架构、工具、形态的目标，运行中的任务继续使用已绑定的版本。

#### Scenario: 更新失败与首次离线
- **WHEN** 模型清单可读，某个 Skill 接口返回 404、不可达或其内容无法解析
- **THEN** 目录及新安装 SHALL 自动使用本地对应工具的 Skill，校验系统、架构、产品及形态。若本地也缺少可用目标，界面应给出原因。

#### Scenario: 负责人撤回有问题的版本
- **WHEN** 负责人从服务接口撤回某平台或某一系统的工具发布目标
- **THEN** 新任务依据当期响应重新判定是否可安装，不能绕过已知的撤回决定。鉴权失败或服务端明确撤回时保留服务端结果。
