# 准备 Claude Code 客户端

## 发布清单

- 产品 `claude-code`，目标版本 `2.1.310`；`lifecycle`：minimum `2.1.310`、maximum `2.1.310`，渠道 `native`、`npm`、`managed`。
- 连接：`baseUrl` 为 `https://token-matrix.com`，协议 `messages`。
- 适配器：`claude-cli-messages`。
- 安装动作：`copyExecutable`，制品是单个可执行文件（Windows 为 `claude.exe`，其余为 `claude`）。
- `urls` 按主、备顺序使用，两个地址共用同一个校验值。镜像是官方文件的原样副本，任何校验不一致都不得安装。

| 系统 | 架构 | urls[0]（我们的镜像） | urls[1]（官方备用） | 校验 |
| --- | --- | --- | --- | --- |
| windows | x64 | https://dlttzuz2ba3ss.cloudfront.net/clients/cli/claude-code/2.1.310/win32-x64/claude.exe | https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/2.1.310/win32-x64/claude.exe | sha256 `f9a3920634ae3b961ee92c2eb58d0051f5f8852b120983d0a4f57b6a5efeba61` |
| windows | arm64 | https://dlttzuz2ba3ss.cloudfront.net/clients/cli/claude-code/2.1.310/win32-arm64/claude.exe | https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/2.1.310/win32-arm64/claude.exe | sha256 `91da8a2247a8806162319bcdf3e70c6ffeeb58b568481a9827fbff167a694edb` |
| macos | x64 | https://dlttzuz2ba3ss.cloudfront.net/clients/cli/claude-code/2.1.310/darwin-x64/claude | https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/2.1.310/darwin-x64/claude | sha256 `28fdbed5a84ef7d4205b5751c7f021e79151c4e319c4a401e48fe6aae86bbb39` |
| macos | arm64 | https://dlttzuz2ba3ss.cloudfront.net/clients/cli/claude-code/2.1.310/darwin-arm64/claude | https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/2.1.310/darwin-arm64/claude | sha256 `ffb64331bc0ee1b69efb7c2c428bd3ab516bc31b75bf60886b356c97c1c25ffd` |
| linux | x64 | https://dlttzuz2ba3ss.cloudfront.net/clients/cli/claude-code/2.1.310/linux-x64/claude | https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/2.1.310/linux-x64/claude | sha256 `b73676430af12f97316a798b8371f81d640f90a58bdcb8f3ce56a835bb47df56` |
| linux | arm64 | https://dlttzuz2ba3ss.cloudfront.net/clients/cli/claude-code/2.1.310/linux-arm64/claude | https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/2.1.310/linux-arm64/claude | sha256 `9c64d9a7442436b65fcd7cc02c1aa0051bb5a7041e7788576ed3b5f29c447d54` |
