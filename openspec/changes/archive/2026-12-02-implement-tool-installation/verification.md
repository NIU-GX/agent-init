# 验证记录

日期：2026-12-02。环境：Windows，开发构建；Codex 保护开启。

## 已完成的检查

- `npm run build`：通过，TypeScript 严格检查及 Vite 构建成功。
- `npm test`：30 项通过，新增 5 项工具网关测试；历史演示状态机测试不代表真实服务验证。
- `npm run test:e2e`：13 项通过，使用 Edge 和模拟 IPC，包含已有安装复用、键盘确认与焦点恢复、未知总量、切换工具保留进度、取消、校验失败重试及窄屏布局。
- `cargo check --manifest-path src-tauri/Cargo.toml`：通过。
- `cargo test --manifest-path src-tauri/Cargo.toml`：30 项通过，3 项默认忽略。工具相关测试共 15 项通过、2 项默认忽略，覆盖官方发布元数据映射、检测失败与未安装的区分、包装器安全解析、版本与进程超时、隔离安装、SHA-256 拒绝、tar 解包与路径穿越/链接拒绝、缓存复用、任务互斥、下载及版本验证阶段取消、恢复清理和请求字段限制。
- `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check`：通过。
- 已检查测试生成的已有安装详情、安装确认截图，800×600 布局可读；360×640 窄屏确认按钮可见且无横向溢出。

## 真实 Claude 检测

显式执行：

```sh
cargo test --manifest-path src-tauri/Cargo.toml tools::tests::local_claude_read_only -- --ignored --exact --nocapture
```

结果：1 项通过。通过生产路径解析与版本执行器检测到：

- 程序来自 npm 全局安装的 `@anthropic-ai/claude-code`。
- 版本：`2.1.241`
- 安装层兼容：是，可以直接复用，无需重装。

仅执行 `--version`；进程环境禁用自动更新和非必要通信。不重新安装或升级 Claude，不执行服务登录、模型请求或配置写入。本机 Codex 未探测、未运行、未安装、未升级、未卸载，未读取或改写其配置与凭据。

## 隔离验证与限制

两种工具的缺失安装、损坏下载、取消、重试和原安装保留均在自动生成的临时目录中验证；制品是固定不可执行文本，Codex 使用真实 gzip/tar 格式包装该文本，版本结果由注入执行器返回。进程适配器测试启动测试程序自身，不启动真实 CLI；不得将这些结果当作真实官方二进制安装实测。

公开元数据夹具来自 Claude 官方发布存储桶及 `openai/codex` GitHub Releases。获取了 Claude 2.1.334 清单和 Codex 0.173.0 平台资产摘要，未下载或执行 Codex 二进制。Claude 新下载域名在本环境返回 403，产品采用可访问的官方存储桶来源。

未做 macOS/Linux 的原生构建和真实安装验证；跨平台制品映射有夹具覆盖，不等价于目标平台联调通过。本机已有兼容 Claude，因此未进行真实新版本下载安装；真实下载端点、磁盘不足、OS 原子提交故障及发布构建需在隔离环境补充现场验证。服务配置、终端启动和模型服务验证属于后续范围，界面不会仅凭安装成功宣称准备就绪。

## 规格与归档

OpenSpec 严格校验通过；tool-installation 新增 6 条要求已同步为主规格，与变更中的要求及 Purpose 完全一致，既有规格保持原样。变更归档至 2026-12-02-implement-tool-installation，14/14 项任务完成。

