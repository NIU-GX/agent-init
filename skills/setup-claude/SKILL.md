---
name: setup-claude
description: 在安装助手中按任务操作准备和验证 Claude Code，移除受管凭据、还原用户配置或恢复中断的安装。
---

# 准备 Claude Code 客户端

用 `read` 读取本次任务工作目录中的 `setup-context.json`。从 `operation` 选择 install、restore、remove 或 recover，只执行本次操作。`root` 是绝对应用数据目录，与任务工作目录分别使用。安装时核对 `platform`、`target` 的产品、系统和架构，使用 `binding` 的网关、协议和模型；备用模型只能取自 `candidates`。还原、移除和中断恢复只需要平台、root 和本地记录。`challenge` 是宿主为本次任务产生的单行随机串。

由 Pi 用 `read`、`write`、`edit` 准备无密钥的本地脚本，用 `run_command` 分步执行。Windows 用 PowerShell，Unix 用 sh，动态路径、模型和参数通过结构化数据和参数数组传递。`setup_progress` 和 `setup_failure` 只用于 UI 回执。失败时先按下文回滚，向 UI 报告具体阶段和工具支持的原因，保留可重试记录。每次都以本次命令退出码和新结果为准。

密钥只在 **install 的配置命令**设置 `credential:true` 时从环境变量 `TOKEN_MATRIX_API_KEY` 注入。该命令在本地进程内取值、合并、备份并写回，全程无输出。禁止用 `read` 读取配置、备份或密钥，禁止把这些内容传给模型、子进程、参数、脚本文本、回执或日志。检查和恢复也使用本地无输出命令，仅暴露成功状态或脱敏错误类别。

离线恢复脚本先在任务临时目录中完成编辑、语法检查，并以独立空目录作为工作目录试运行 recover。草稿失败时就地修正并复测；通过后一次性原子发布到 root 的固定路径，本轮后续步骤复用已封存的脚本。
下载制品第一次与清单摘要不符时，丢弃本次临时副本，在本任务内从清单允许的来源重新下载一次到全新路径，独立计算并核对清单中的原摘要。再次不符则停止使用该制品并报告 digestMismatch。

## install · 准备 Claude Code

1. `setup_progress` 报告 `phase=detect`。用 `Get-Command -All` 或 `command -v`，再检查 npm 全局 prefix、用户 `.local/bin`、`root/bin`、`root/pi-clients/claude` 和历史 `root/clients/*/client.json`。解析普通 `claude` 入口的实际文件；识别多个不同实例或同名未知包装器时报告冲突。旧受管包装器仅当内容和所指二进制均能核实时复用。
2. 原生文件先比对 `target.artifact.sha256`。其他原生版本用安装路径中的版本、包元数据或历史记录作为线索，查 Claude Code 官方发行目录该版本 `manifest.json` 的本机 OS/arch 摘要（Linux 考虑 musl），比对实际文件；旧记录可提供先前验收的摘要。完成身份核验后再执行 `--version`。npm 安装须核实 `npm ls --global --prefix <原前缀> --long --json @anthropic-ai/claude-code`、包名、包内 bin、普通命令指向和实际 Node。原生 npm bin 记录其自身，JS bin 记录 Node 和 script 的绝对路径。
3. 按三段整数比较版本。达到 `lifecycle.minimum`（缺省为 `target.version`）报告 `preparation=reuse`。较低时报告 `phase=upgrade, preparation=upgrade`，在允许的原渠道升级。npm 使用原 prefix 安装 `@anthropic-ai/claude-code@<目标版本>`，官方 native 使用已核验原程序执行 `install <目标版本>`。受管安装按下一步准备新版本。升级后复查普通入口、身份和版本。
4. 缺失时报告 `phase=download, preparation=install`。对 `copyExecutable` 按 `artifact.urls` 顺序用 HTTPS 下载，不携带凭据；逐跳只接受原 origin 或 `redirectOrigins`，限制下载时间和大小。可复用 `root/artifacts/<sha256>` 中重新验过摘要的制品。仅在 SHA-256 匹配后，报告 `phase=install`，复制到 `root/pi-clients/claude/<版本>` 的同卷暂存位置，命名为 `claude` 或 `claude.exe`。Unix 设置执行位，核验 `--version` 后再原子发布。失败清理本次暂存。向用户 PATH 中可写的 bin 发布普通入口；若使用 `root/bin`，只将该目录幂等加入用户 PATH。Windows 保留原用户 Path 类型和值，Unix 使用对应登录 shell 的用户配置。保留已有的同名非受管入口并报告冲突。检查新终端解析到预期程序。

### Windows 上的受管终端入口升级

检测时先用绝对路径规范化分隔符，按 Windows 大小写规则去重。`Get-Command -All` 可能以两种写法返回同一个文件。版本目录和下载缓存不参与 PATH 冲突计数。旧版助手曾把已验证的原生程序复制为 `~/.local/bin/claude.exe`。普通入口是独立文件、没有链接或安装收据，也可能属于这种布局。

当 PATH 中只有一个有效入口，且它位于用户 `.local/bin` 或 `root/bin`，确认该文件、`root/pi-clients/claude/<旧版本>/claude.exe` 和官方旧版 Windows 清单的 SHA-256 全部相同。检查各级目录和这两个文件均为预期位置的普通目录或文件，没有重解析点，核对 `managed` 在允许渠道内。这种组合按受管升级继续。缺少该组合时，按上文分别核实官方原生安装或 npm 的原渠道。

报告 upgrade。先复核目标缓存或按第 4 步下载，校验清单摘要，发布到新的目标版本目录，执行其 `--version` 核实目标版本。重复执行时允许复用已经核验的目标版本目录。对于上述已核实的普通文件入口，使用以下 Windows PowerShell 函数切换入口。四个参数分别是已核实的新版本 exe、普通入口、官方旧摘要及目标摘要。正在运行的旧版本可以继续使用其原映像。遇到共享冲突保留当前会话并报 `updateBusy`；权限不足报 `updatePermission`。不要因为检测到旧进程就提前退出。切换后从新终端核实路径、摘要和版本，继续配置与探针。遇到新终端 PATH 中不同的有效实例报 `unknownSource`。

```powershell
function Publish-ClaudeEntry([string]$source, [string]$entry, [string]$oldHash, [string]$newHash) {
    $ErrorActionPreference = 'Stop'
    function Digest([string]$path) {
        $stream = [IO.File]::OpenRead($path)
        $sha = [Security.Cryptography.SHA256]::Create()
        try { return [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-', '') }
        finally { $stream.Dispose(); $sha.Dispose() }
    }
    if ((Digest $source) -ine $newHash) { throw 'digestMismatch' }
    $current = Digest $entry
    if ($current -ieq $newHash) { return }
    if ($current -ine $oldHash) { throw 'instanceChanged' }
    $stage = $entry + '.' + [Guid]::NewGuid().ToString('N') + '.tmp'
    $backup = $entry + '.' + [Guid]::NewGuid().ToString('N') + '.previous'
    try {
        [IO.File]::Copy($source, $stage, $false)
        if ((Digest $stage) -ine $newHash) { throw 'digestMismatch' }
        if ((Digest $entry) -ine $oldHash) { throw 'instanceChanged' }
        [IO.File]::Replace($stage, $entry, $backup)
        if ((Digest $backup) -ine $oldHash -or (Digest $entry) -ine $newHash) { throw 'instanceChanged' }
        # Windows 可能在旧进程退出前保留其映像。旧版本目录仍保有已校验原件。
        try { [IO.File]::Delete($backup) } catch [IO.IOException] { } catch [UnauthorizedAccessException] { }
    } finally { [IO.File]::Delete($stage) }
}
```

### Claude 用户配置

按下节事务修改 `CLAUDE_CONFIG_DIR` 下的 `settings.json`，未设置时使用用户主目录 `.claude/settings.json`。解析 JSON，保留用户设置及无关 `env` 字段。设置 `$schema` 为 `https://json.schemastore.org/claude-code-settings.json`，`model` 为所选模型，`env.ANTHROPIC_BASE_URL` 为绑定网关去除尾部 `/v1` 和斜杠后的地址，`env.ANTHROPIC_AUTH_TOKEN` 为注入的 Key，`env.CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC` 为字符串 `"1"`。备份后清除旧 `apiKeyHelper` 及配置中抢占认证、模型或网关的 `ANTHROPIC_API_KEY`、`ANTHROPIC_CUSTOM_HEADERS`、`ANTHROPIC_MODEL`、`ANTHROPIC_DEFAULT_*MODEL*`、`CLAUDE_CODE_OAUTH_TOKEN`、`CLAUDE_CODE_SUBAGENT_MODEL`、`CLAUDE_CODE_USE_BEDROCK/VERTEX/FOUNDRY`。检查进程和用户环境中生效的同类覆盖，若与绑定冲突，报告 `configConflict`，不输出值。remove 的凭据路径是 `["env","ANTHROPIC_AUTH_TOKEN"]`。

## 安装事务与离线操作

1. 在第一次改动配置之前，用 `write` 在临时位置生成本机离线恢复脚本，经语法检查后原子发布到 `root/skill-offline-claude.ps1`（Windows）或 `root/skill-offline-claude.sh`（Unix，权限 0700）。脚本从当前工作目录 `root` 打开 `connection-claude.pending` 和 `connection-claude.saved`，只接受环境变量 `TOKEN_MATRIX_OPERATION` 的 `recover`、`remove`、`restore` 三个值。实现下面三个分支，成功退出 0，冲突或损坏非零退出。它必须能在新进程中断网执行，无需 Pi、安装工作目录、账户 Key 或宿主产品脚本；若需解析器，固定已验证的本地运行时绝对路径。更新脚本时确保仍能处理现有记录。在真实 root 执行 recover 后再写配置。
2. `setup_progress(configure)`。以本机的实际配置路径为准，核对旧记录的路径和事务 ID，拒绝意外链接、目录跳转和损坏记录。解析现有配置，文件不存在记为 null，空文件单独保存。先把原始字节写入相邻的独占 `配置路径.<id>.bak`，验证 SHA-256。配置、索引和快照限制为当前用户可访问。通过同目录临时文件原子替换，写前再次核对原值。
3. 兼容旧索引。pending 是事务项数组，saved 含 `layers`（按提交顺序的事务项数组列表）、`committed`（最后提交的 id）及可选 `desktopDirectory`。每项含 `path,id,before,after`，before/after 为文件 SHA-256 或 null。另存 `keyHash`（凭据 UTF-8 原文 SHA-256）、`keyFields`（键为字段路径数组的紧凑 JSON，值为字段值的 SHA-256，字段缺失用 null）。值按旧格式递归排序对象键后用紧凑 JSON 的 UTF-8 字节计算摘要。始终记录凭据路径，其他字段登记实际改动。记录里只存摘要、路径及恢复所需元数据；旧原值只存在受限备份中。
4. 在覆盖配置前原子写 pending。探针通过后复查入口摘要、配置、模型和 keyHash，再原子提交 saved，最后清除本次 pending。每次安装都单独备份本轮写前的实际配置。成功提交时将 saved.layers 原子替换为仅含本轮事务的一层，committed 指向本轮；提交后才清理旧索引独占且路径及摘要已验证的备份。未提交就失败或取消，立即 recover；进程意外退出留给下次 recover。

### 写前原件与还原预检

每轮先列齐本次会改动的位置。对已有文件，使用下面的本机命令把原始字节复制到该轮独占的 `.bak`，重新打开副本并与索引 `before` 比较。原先缺失的文件记录 `before=null`。所有原件通过校验后才发布 `.pending` 和写第一项配置。探针通过时再次从磁盘预检整批原件，然后原子提交仅含本轮的一层 `.saved`。若其中一项丢失或损坏，保留上一轮 `.saved` 和可用原件，报告 `restoreConflict`。

Windows 在本地配置命令与离线恢复脚本中使用以下复制步骤。调用前校验源和目标父目录、文件类型、权限及事务 ID。还原时用同一命令从 `.bak` 复制到配置文件同目录的独占暂存文件。整批预检通过，且真实配置仍匹配预检状态后，再原子替换。每次还原都核对写回结果，成功后才清理索引。

```powershell
function Copy-VerifiedSnapshot([string]$source, [string]$destination, [string]$expected) {
    [IO.File]::Copy($source, $destination, $false)
    $sha = [Security.Cryptography.SHA256]::Create()
    $stream = [IO.File]::OpenRead($destination)
    try { $actual = [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-', '') }
    finally { $stream.Dispose(); $sha.Dispose() }
    if ($actual -ine $expected) { throw 'restoreConflict' }
}
function Restore-VerifiedSnapshot([string]$backup, [string]$target, [string]$before, [string]$after) {
    $stage = $target + '.' + [Guid]::NewGuid().ToString('N') + '.tmp'
    try {
        Copy-VerifiedSnapshot $backup $stage $before
        $sha = [Security.Cryptography.SHA256]::Create()
        $stream = [IO.File]::OpenRead($target)
        try { $current = [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-', '') }
        finally { $stream.Dispose(); $sha.Dispose() }
        if ($current -ine $after) { throw 'restoreConflict' }
        [IO.File]::Replace($stage, $target, [System.Management.Automation.Language.NullString]::Value)
    } finally { [IO.File]::Delete($stage) }
}
```

上述 `Restore-VerifiedSnapshot` 用于原文件和现文件都存在、整文件摘要符合记录的情形。原先缺失、当前已删除或需要合并无关编辑时，按下文 recover、restore 分支处理。

macOS、Linux 在相同位置使用下面的命令，参数依次为普通源文件、全新的绝对目标路径和预期小写摘要。若进程中断，下一轮使用新的事务 ID。

```sh
copy_verified_snapshot() (
    umask 077
    set -C
    cat < "$1" > "$2" || exit 1
    if command -v sha256sum >/dev/null 2>&1; then
        digest=$(sha256sum < "$2") || exit 1
    else
        digest=$(shasum -a 256 < "$2") || exit 1
    fi
    [ "${digest%% *}" = "$3" ]
)
```

如果旧 `.pending` 缺少一项原件，先比较该项当前内容与 `before`。两者摘要一致时可用同一复制步骤补回该原件。若当前内容已经变化，只接受能与 `before` 核对一致的历史原件。整批预检失败时保留现场，向宿主报告恢复冲突。

### recover

以 `root` 为工作目录设置 `TOKEN_MATRIX_OPERATION=recover` 后运行本平台离线脚本。无 pending 即成功；有关记录但缺脚本的旧安装，由 Pi 依本节生成兼容脚本。只接受当前用户的预期配置位置、普通备份文件及仅由字母数字或连字符组成的 id。先比对 saved.committed，已提交则仅清理残余 pending 和不再引用的临时备份。未提交时校验备份，逐项逆序处理：现值等于 before 则跳过，等于 after 则原样恢复；客户端另写了配置时，仅恢复仍匹配 `keyFields` 的字段，保留无关编辑。旧记录仅有整文件摘要时用整文件比较。有歧义的受管值或缺失原件，保留记录并报冲突。所有写入复核后再清理日志，重跑得到同一结果。

### remove

设置 `TOKEN_MATRIX_OPERATION=remove`，在 root 执行同一脚本。先 recover，再检查最近一层的凭据字段。字段已缺失或无受管记录即完成；当前值摘要不等于 keyHash 则报冲突。相符时先持久化 `removedKey=true`，再仅删除产品凭据字段。保留还原链；若中途退出，重试仍需完成字段删除。旧记录无 keyHash 时不凭字段名猜测凭据归属。

### restore

设置 `TOKEN_MATRIX_OPERATION=restore`，在 root 执行同一脚本。先 recover，再逆序预检所有层的备份和变更。现值符合 after 则按原字节恢复（原先缺失则删除）；现值等于原件视为该步已完成。当有其他编辑时，逐个受管字段核对 keyFields，允许凭据因 removedKey 已缺失，合并回原值或删除原先缺失的字段，保留新增用户设置。旧 `undoFields` 采用同样的顶层字段摘要比较。遇到受管字段被另改或备份校验失败时停止，保留备份。预检通过后分层执行，每层验证并更新 saved 后再删该层独占备份，最后一层完成才删除 saved。无记录时可重复成功。三个管理操作执行成功后，均用 `write` 在**任务工作目录**写 `skill-result.json`，仅含 `{"challenge":"本次 challenge 原值"}`。离线脚本本身以退出码交付。

## install · 验收并提交

配置完成后报告 `phase=verify`，在无项目设置的空目录直接调用 `run_command`。把下面参数中的占位符换成实际值。JS 包入口的 program 为已核验的 Node，在 args 最前面插入包内 script 的绝对路径。直接运行真实客户端，禁止 shell、管道、回显、包装脚本或代发 HTTP 请求充当探针。

```json
{"purpose":"probe","program":"<program>","args":["-p","Reply with only <challenge>","--output-format","json","--tools","","--no-session-persistence","--strict-mcp-config"],"cwd":"<空目录>"}
```

`run_command` 从客户端原始 stdout 识别完整 challenge。Pi 同时检查退出码为 0、Claude JSON 的 `type=result`、`subtype=success`、`is_error=false` 且 `result` 去除首尾空白后恰为本次 challenge。禁止从提示词或诊断行取证。失败先 recover；仅明确模型不兼容时按 candidates 换模型并重新配置、验证。鉴权失败停止。通过后按事务提交 saved，用 `write` 在任务工作目录写 `skill-result.json`，形如 `{"entry":{"program":"实际绝对路径","args":[],"desktop":false,"model":"实测模型","version":"实际版本","hashes":["程序 SHA-256"]},"challenge":"本次 challenge 原值"}`。npm JS 入口另加 script，hashes 按 program、script 的顺序填小写十六进制 SHA-256。交互启动参数不含探针参数。

## 发布清单

```json
{
  "schemaVersion": 2,
  "name": "setup-claude",
  "version": "2.0.0",
  "platform": "claude",
  "displayName": "Claude",
  "steps": [
    "detect",
    "download",
    "install",
    "configure",
    "verify"
  ],
  "targets": [
    {
      "os": "windows",
      "arch": "x64",
      "kind": "cli",
      "product": "claude-code",
      "version": "2.1.334",
      "adapter": "claude-cli-messages",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "messages"
      },
      "artifact": {
        "urls": [
          "https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/2.1.334/win32-x64/claude.exe"
        ],
        "redirectOrigins": [],
        "sha256": "2d475c75332dfeb351a5b3596afdef2d9c9a221364b8c975c52bf350a3f62886",
        "install": {
          "operation": "copyExecutable"
        }
      },
      "lifecycle": {
        "minimum": "2.1.334",
        "channels": [
          "native",
          "npm",
          "managed"
        ]
      }
    },
    {
      "os": "windows",
      "arch": "arm64",
      "kind": "cli",
      "product": "claude-code",
      "version": "2.1.334",
      "adapter": "claude-cli-messages",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "messages"
      },
      "artifact": {
        "urls": [
          "https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/2.1.334/win32-arm64/claude.exe"
        ],
        "redirectOrigins": [],
        "sha256": "311d82699465cbc7f3e3ac1e6696290526164079bcf039a376a4f3c19fd67c63",
        "install": {
          "operation": "copyExecutable"
        }
      },
      "lifecycle": {
        "minimum": "2.1.334",
        "channels": [
          "native",
          "npm",
          "managed"
        ]
      }
    },
    {
      "os": "macos",
      "arch": "x64",
      "kind": "cli",
      "product": "claude-code",
      "version": "2.1.334",
      "adapter": "claude-cli-messages",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "messages"
      },
      "artifact": {
        "urls": [
          "https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/2.1.334/darwin-x64/claude"
        ],
        "redirectOrigins": [],
        "sha256": "43556d67d6755a222191954ea4f76c8059a0f39b18b62b80f556da469c4809a1",
        "install": {
          "operation": "copyExecutable"
        }
      },
      "lifecycle": {
        "minimum": "2.1.334",
        "channels": [
          "native",
          "npm",
          "managed"
        ]
      }
    },
    {
      "os": "macos",
      "arch": "arm64",
      "kind": "cli",
      "product": "claude-code",
      "version": "2.1.334",
      "adapter": "claude-cli-messages",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "messages"
      },
      "artifact": {
        "urls": [
          "https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/2.1.334/darwin-arm64/claude"
        ],
        "redirectOrigins": [],
        "sha256": "99400f510692e6ff7ce1a5b816c2e88ad5ac8f67e4aac6dfca57d3ac6f6a127d",
        "install": {
          "operation": "copyExecutable"
        }
      },
      "lifecycle": {
        "minimum": "2.1.334",
        "channels": [
          "native",
          "npm",
          "managed"
        ]
      }
    },
    {
      "os": "linux",
      "arch": "x64",
      "kind": "cli",
      "product": "claude-code",
      "version": "2.1.334",
      "adapter": "claude-cli-messages",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "messages"
      },
      "artifact": {
        "urls": [
          "https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/2.1.334/linux-x64/claude"
        ],
        "redirectOrigins": [],
        "sha256": "38f89b5acce0c658cd0145adb53b27bcd26fa046f068d858f2df98c9f0467b05",
        "install": {
          "operation": "copyExecutable"
        }
      },
      "lifecycle": {
        "minimum": "2.1.334",
        "channels": [
          "native",
          "npm",
          "managed"
        ]
      }
    },
    {
      "os": "linux",
      "arch": "arm64",
      "kind": "cli",
      "product": "claude-code",
      "version": "2.1.334",
      "adapter": "claude-cli-messages",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "messages"
      },
      "artifact": {
        "urls": [
          "https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases/2.1.334/linux-arm64/claude"
        ],
        "redirectOrigins": [],
        "sha256": "a15c00ae43f61525d9820ba3b7c723093228dcb5ed26c1285ca9760f7c95adf9",
        "install": {
          "operation": "copyExecutable"
        }
      },
      "lifecycle": {
        "minimum": "2.1.334",
        "channels": [
          "native",
          "npm",
          "managed"
        ]
      }
    }
  ]
}
```
