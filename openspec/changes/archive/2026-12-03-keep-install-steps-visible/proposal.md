## Why

助手检测到已有客户端后会删除步骤条中的下载和安装节点；选择原渠道升级时还会替换安装节点。用户需要在整个任务期间看到相同的五个步骤。

## What Changes

- 步骤条始终展示原有五步，按实际任务阶段更新当前节点。

## Capabilities

### Modified Capabilities

- `agent-workspace-ui` 固定任务步骤条的名称与顺序。

## Impact

调整任务页的显示及端到端测试。
