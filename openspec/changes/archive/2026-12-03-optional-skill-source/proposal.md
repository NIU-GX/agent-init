## Why

未部署 Skill 服务器时，标签构建会失败，手动构建的安装包也无法加载平台适配说明。仓库内已有与当前应用版本匹配的三个平台 Skill。

## What Changes

- 手动打包和标签发布默认携带并读取仓库 Skill。
- 构建时提供有效 HTTPS 索引地址和 Ed25519 公钥后，使用服务器目录及其签名验证流程。

## Capabilities

### Modified Capabilities

- `setup-agent` 支持随包和服务器两种 Skill 来源。

## Impact

涉及 GitHub Actions 发布配置、Tauri 资源、Rust 目录选择、测试和发布说明。客户端安装流程和系统权限沿用现有实现。
