# 准备 Gemini 客户端（Antigravity CLI）

## 发布清单

- 产品 `antigravity-cli`，目标版本 `1.5.23`；`lifecycle`：minimum `1.5.23`、maximum `1.5.23`，渠道 `native`、`managed`。
- 连接：`baseUrl` 为 `https://token-matrix.com`，协议 `gemini`。
- 安装动作：macOS 和 Linux 为 `extractExecutable`，归档成员 `antigravity`；Windows 为 `copyExecutable`，制品是单个 `.exe`。
- 官方备用地址来自 Google 的更新服务（`antigravity-cli-auto-updater`），其稳定版清单为 `https://antigravity-cli-auto-updater-974169037036.us-central1.run.app/manifests/<平台>.json`。
- `urls` 按主、备顺序使用，两个地址共用同一个校验值。镜像是官方文件的原样副本，任何校验不一致都不得安装。

| 系统 | 架构 | urls[0]（我们的镜像） | urls[1]（官方备用） | 校验 |
| --- | --- | --- | --- | --- |
| windows | x64 | https://dlttzuz2ba3ss.cloudfront.net/clients/cli/agy/1.5.23/windows_amd64/cli_windows_x64.exe | https://storage.googleapis.com/antigravity-public/antigravity-cli/1.5.23-4790387785728000/windows-x64/cli_windows_x64.exe | sha512 `8c87ca1fa199422588b0de45d246f959e37afc070093c3e31a0961b74ab687039d605f182ac1cbd8b1af14413f0546074b96319d58e8900246c324d060199cdd` |
| windows | arm64 | https://dlttzuz2ba3ss.cloudfront.net/clients/cli/agy/1.5.23/windows_arm64/cli_windows_arm64.exe | https://storage.googleapis.com/antigravity-public/antigravity-cli/1.5.23-4790387785728000/windows-arm/cli_windows_arm64.exe | sha512 `7af4453ad70175783a99074e3e969f16be94767ee5e365f48444ed6c159b03054c6970b1d24847a3439af8e60e306f4de128e2e4a7e270c2290130c975e4278a` |
| macos | x64 | https://dlttzuz2ba3ss.cloudfront.net/clients/cli/agy/1.5.23/darwin_amd64/cli_mac_x64.tar.gz | https://storage.googleapis.com/antigravity-public/antigravity-cli/1.5.23-4790387785728000/darwin-x64/cli_mac_x64.tar.gz | sha512 `ad6fe054c3a8023e2d6faed5bc40b493a86173bfe5ea8e93fcfd4c64c620da8201dd2acef128ef49f11379080852d16188d6d587a0a8ce37f0d39b4de4b64dcf` |
| macos | arm64 | https://dlttzuz2ba3ss.cloudfront.net/clients/cli/agy/1.5.23/darwin_arm64/cli_mac_arm64.tar.gz | https://storage.googleapis.com/antigravity-public/antigravity-cli/1.5.23-4790387785728000/darwin-arm/cli_mac_arm64.tar.gz | sha512 `cb909cb8f3d72d2681b7f024fb7d95b58ef7fdffbca8f762bb839685b3f17ad537c15b4633aa3fb33fbd41f3414f59e14d7d637582a9186e817d901cf0e1ff90` |
| linux | x64 | https://dlttzuz2ba3ss.cloudfront.net/clients/cli/agy/1.5.23/linux_amd64/cli_linux_x64.tar.gz | https://storage.googleapis.com/antigravity-public/antigravity-cli/1.5.23-4790387785728000/linux-x64/cli_linux_x64.tar.gz | sha512 `cc4e39f1b45ea810ffebb0616d0d411202462429078fc95bd70ca944f6d9845c55b07c2a768107b19460aa8b7cdd83ec6894d050d43eba56dcee36414ca88397` |
| linux | arm64 | https://dlttzuz2ba3ss.cloudfront.net/clients/cli/agy/1.5.23/linux_arm64/cli_linux_arm64.tar.gz | https://storage.googleapis.com/antigravity-public/antigravity-cli/1.5.23-4790387785728000/linux-arm/cli_linux_arm64.tar.gz | sha512 `88cae256113f33260a6bff218c23e69724f07d2e62a50637b0195b5082abd73e7d2189fde58ed7ee8d6014b1720e71feab529f9a3579ddc26834c3c9eeeaa4e3` |
