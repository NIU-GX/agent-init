# 工具发布元数据夹具

于 2026-12-02 从官方来源获取，仅包含公开版本和完整性信息，不包含 CLI 程序、用户配置或凭据。

- `claude-manifest.json`：官方存储桶 `https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/2.1.334/manifest.json` 的原始清单。
- `codex-release.json`：`https://api.github.com/repos/openai/codex/releases/latest` 返回的 `rust-v0.173.0` 发布信息，裁剪为版本及六种目标平台的 tar.gz 名称、URL、SHA-256 digest 和大小。

测试用这些夹具确认平台映射、版本一致性、官方地址匹配与缺失摘要的拒绝行为。安装任务测试的“二进制”是不可执行的固定文本，由注入的版本执行器返回测试版本；真实进程适配器测试运行 Rust 测试程序自身，不运行本机 Claude/Codex。只有显式运行 `local_claude_read_only` 才调用已有 Claude 的 `--version`。
