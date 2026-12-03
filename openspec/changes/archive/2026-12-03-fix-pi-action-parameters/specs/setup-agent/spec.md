## ADDED Requirements

### Requirement: 安装工具按动作传参

Pi 工具 SHALL 仅将适用于当前动作的参数提交给宿主，保留宿主对任务、前置条件和连接配置的校验。

#### Scenario: 配置后核验
- **WHEN** 模型调用 inspect、detect 或 verify 时重复携带候选模型、协议或字段组
- **THEN** 使用已有绑定执行请求的动作，不切换模型或协议，不消耗参数纠错预算。

#### Scenario: 配置字段留空
- **WHEN** configure 的字段组为 null、空数组或省略
- **THEN** 宿主按当前授权连接计算需要合并的字段。显式提供的非空字段组仍受允许名单限制。
