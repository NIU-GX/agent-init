# desktop-foundation Specification

## Purpose

记录轻量级桌面应用的技术基础、开发方式与需求管理约定，作为后续业务功能和架构变更的共同基线。该规格明确支持的平台、前端与系统层职责、构建入口和变更流程，确保后续开发遵循一致且可验证的工程约定。

## Requirements

### Requirement: Desktop technology stack
项目 SHALL 使用 Tauri 2、Vue 3、TypeScript 和 Vite 构建桌面应用，使用 npm 管理前端依赖、Cargo 管理 Rust 依赖。

#### Scenario: Build frontend
- **WHEN** 开发者安装依赖后运行 `npm run build`
- **THEN** TypeScript 类型检查通过并生成 `dist/` 前端资源

#### Scenario: Start desktop development
- **WHEN** 开发者在已安装系统依赖的平台运行 `npm run tauri dev`
- **THEN** 启动 Vite 开发服务并打开加载前端界面的 Tauri 桌面窗口

### Requirement: Cross-platform desktop scope
项目 SHALL 以 Windows、macOS 和 Linux 为目标平台，分别在目标平台执行构建和验证。

#### Scenario: Package on target platform
- **WHEN** 开发者在具备目标平台工具链和系统依赖的环境运行 `npm run tauri build`
- **THEN** 为当前平台构建桌面应用及安装包

### Requirement: Specification-driven development
项目 SHALL 仅在用户明确要求使用 spec（OpenSpec）时启用该流程。业务功能范围明确后再实施。

#### Scenario: Plan a feature
- **WHEN** 用户明确要求使用 OpenSpec 管理新功能或架构变更
- **THEN** 在 `openspec/changes/` 中记录 proposal、design、specs 和 tasks

#### Scenario: Complete a feature
- **WHEN** 使用 OpenSpec 管理的变更完成且验证通过
- **THEN** 将变更规格同步到 `openspec/specs/` 并归档变更

