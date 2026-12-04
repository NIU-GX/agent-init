# Design

## Context

实测 GET /v1/model 返回 404，GET /v1/models 返回 data 数组。family 与 tools 分别表示平台和支持的工具。当前返回 GPT/Codex、Claude/Claude Code、Gemini/Antigravity CLI。

## Decisions

- 每条记录保留 family 和 tools，平台页展示去重的平台与工具组合。安装前重取模型列表，并按所选组合限定客户端候选。
- 工具与 Skill 身份明确对应，Skill 提供本机目标的形态、产品、版本和可信下载源。宿主拒绝产品或形态不符的清单。
- Codex Desktop 使用官方桌面包并通过同包运行时验证；其他工具只匹配 CLI。缺少发布目标的系统显示不可用。
- 保留已支持的旧工具连接以支持已安装客户端。新选择严格依赖服务声明。
- Skill 从 Token Matrix 同域三个固定接口按 family 获取，复用模型接口 Bearer 鉴权。开发、打包与运行均无需 GitHub Skill 发布变量。响应结构尚待服务端定稿，先将字符串解码封装在远程 Skill 解析模块，以本地夹具验证。

## Risks / Trade-offs

各系统的发布渠道和产品身份不同，必须按系统和架构确认。实测只用用户授权的 Key 查询模型列表和 Skill 接口。安装链路使用本地网关和测试凭据验证。
