# 准备 Codex 客户端

## 发布清单

- 产品 `codex`，目标版本 `0.173.0`；`lifecycle`：minimum `0.173.0`、maximum `0.173.0`，渠道 `npm`、`managed`。
- 连接：`baseUrl` 为 `https://token-matrix.com`，协议 `responses`。
- 适配器：`codex-cli-responses`。
- 安装动作：`extractExecutable`，制品是 tar.gz 归档，只取下列成员：windows x64：`codex-x86_64-pc-windows-msvc.exe`；windows arm64：`codex-aarch64-pc-windows-msvc.exe`；macos x64：`codex-x86_64-apple-darwin`；macos arm64：`codex-aarch64-apple-darwin`；linux x64：`codex-x86_64-unknown-linux-musl`；linux arm64：`codex-aarch64-unknown-linux-musl`。
- 官方备用地址会重定向到 `https://release-assets.githubusercontent.com`，该源可信。
- `urls` 按主、备顺序使用，两个地址共用同一个校验值。镜像是官方文件的原样副本，任何校验不一致都不得安装。

| 系统 | 架构 | urls[0]（我们的镜像） | urls[1]（官方备用） | 校验 |
| --- | --- | --- | --- | --- |
| windows | x64 | https://dlttzuz2ba3ss.cloudfront.net/clients/cli/codex/0.173.0/codex-x86_64-pc-windows-msvc.exe.tar.gz | https://github.com/openai/codex/releases/download/rust-v0.173.0/codex-x86_64-pc-windows-msvc.exe.tar.gz | sha256 `cab5be1737a9a030b0455953ba36a1fd779fed9869d726a32f2a9d3247d65540` |
| windows | arm64 | https://dlttzuz2ba3ss.cloudfront.net/clients/cli/codex/0.173.0/codex-aarch64-pc-windows-msvc.exe.tar.gz | https://github.com/openai/codex/releases/download/rust-v0.173.0/codex-aarch64-pc-windows-msvc.exe.tar.gz | sha256 `0bad751ba7bab0f6cce48fe2fea76aeaac01e11fadf5ace601fce0032b1694f5` |
| macos | x64 | https://dlttzuz2ba3ss.cloudfront.net/clients/cli/codex/0.173.0/codex-x86_64-apple-darwin.tar.gz | https://github.com/openai/codex/releases/download/rust-v0.173.0/codex-x86_64-apple-darwin.tar.gz | sha256 `3e12f3da9e9fadfabaf1985b27dc7fd6f320a015f5f807670d71cdc4d033f3db` |
| macos | arm64 | https://dlttzuz2ba3ss.cloudfront.net/clients/cli/codex/0.173.0/codex-aarch64-apple-darwin.tar.gz | https://github.com/openai/codex/releases/download/rust-v0.173.0/codex-aarch64-apple-darwin.tar.gz | sha256 `b86f5558ea21fbbbbd17bab6144484ef22988cc9cefb3e58e2d438b463ad949e` |
| linux | x64 | https://dlttzuz2ba3ss.cloudfront.net/clients/cli/codex/0.173.0/codex-x86_64-unknown-linux-musl.tar.gz | https://github.com/openai/codex/releases/download/rust-v0.173.0/codex-x86_64-unknown-linux-musl.tar.gz | sha256 `9f2e6e3cc1979d74c262aab702db9c1140d3c7480594e7bc02955544ccd24619` |
| linux | arm64 | https://dlttzuz2ba3ss.cloudfront.net/clients/cli/codex/0.173.0/codex-aarch64-unknown-linux-musl.tar.gz | https://github.com/openai/codex/releases/download/rust-v0.173.0/codex-aarch64-unknown-linux-musl.tar.gz | sha256 `a85c2cbc13783d191e1828c2474e86099a6d9350dddff42aa5fd88b6d07c39cc` |
