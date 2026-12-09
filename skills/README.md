# 套件安装 Skill

唯一发布源是 [setup-suite/SKILL.md](./setup-suite/SKILL.md)。工作台工具和授权 Agent 共享安装协议、回执格式和发布清单。宿主通过 `setup-context.json` 的 `platform` 选择 `ccswitch`、`orca`、`codex`、`claude` 或 `agy`，每次执行一个组件。

正式版使用 `GET https://token-matrix.com/v1/setup/suite`，请求头为 `Authorization: Bearer <key>`。成功时返回 UTF-8 Markdown 原文，或 JSON 对象 `{"object":"sub2api.setup_skill","platform":"suite","data":"<完整 Markdown>"}`。服务端应验证 Key，按实际情况返回 401、403 或 404。模型权限仍由 `/v1/models` 确定。

开发版和 `local-skills` 构建使用同一源文件。线上预检将接口返回的正文与本次提交比较。旧版客户端仍依赖原接口，替换服务端路由时需考虑已有安装版本。

正式版每轮安装优先读取远程 Skill。网络异常、接口缺失、限流或响应解码失败时，应用自动使用随安装包发布的 `setup-suite/SKILL.md`，并记录切换原因。服务端返回 401、403 或 410 时终止本轮安装。

CC Switch 和 Orca 的默认安装包分别位于发布清单的 `components.ccswitch.targets` 和 `components.orca.targets`。服务端可将自有 HTTPS 下载地址放在对应系统、架构的 `artifact.urls` 首位，后续地址作为备用。镜像提供相同文件时保留 `artifact.sha256`；更换版本时同步更新 `version`、摘要及所需的 `lifecycle.minimum`。
