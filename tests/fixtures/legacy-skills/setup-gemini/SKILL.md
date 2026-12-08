---
name: setup-gemini
description: 在安装助手中通过 Pi 安装和验证 Antigravity CLI（agy），管理 Gemini 连接凭据并离线恢复用户配置。
---

# Antigravity CLI

用 `read` 读取本次工作目录的 `setup-context.json`。按 `operation` 选择下面的操作。`root` 是应用数据目录，索引文件名中的 `platform` 取自上下文。`target` 指定本机制品，`binding` 指定本次网关和模型，`candidates` 是可选模型。`challenge` 是本次完整随机串。记住本次工作目录，以便最终写回执。

Pi 用 `read`、`write`、`edit` 处理非敏感文件，用 `run_command` 执行本机命令。按实际阶段调用 `setup_progress`。含凭据的配置、备份、原始环境值只在本地命令进程内处理，输出限于状态及必要的路径、版本和摘要。密钥正文不能进入工具参数、文件工具回显、日志或回执。无法继续时先处理待办，用 `setup_failure` 报告对应原因。

离线恢复脚本先在任务临时目录中完成编辑、语法检查，并以独立空目录作为工作目录试运行 recover。草稿失败时就地修正并复测；通过后一次性原子发布到 root 的固定路径，本轮后续步骤复用已封存的脚本。
下载制品第一次与清单摘要不符时，丢弃本次临时副本，在本任务内从清单允许的来源重新下载一次到全新路径，独立计算并核对清单中的原摘要。再次不符则停止使用该制品并报告 digestMismatch。

## install

1. 报告 `detect`。按下文准备离线脚本，执行中断恢复后再变更安装或配置。Windows 用 `Get-Command agy -All` 检查普通命令；Unix 逐个检查 PATH 中的 agy 并解析符号链接。同时检查用户 .local/bin、root/bin、root/pi-clients/antigravity 的版本目录和历史安装记录。Windows 先将绝对路径统一分隔符并按大小写不敏感去重，Unix 按解析后的实际路径去重。单独列出 PATH 生效的入口、历史版本目录和下载缓存。若唯一有效入口是用户 .local/bin 或 root/bin 中的独立副本，以可信旧版本制品或先前验收摘要分别核对入口及受管版本文件，再识别为同一受管安装。不同的有效 PATH 入口不可仅凭内容相同合并。目录名只作版本线索，版本以核验后的程序为准。遇到多个相互冲突的入口或未知包装器，报 `unknownSource`。旧版 root/terminal/antigravity/agy 或原生程序旁的 agy.ps1 带有 `# Token Matrix / Antigravity CLI` 标记时，静态定位其指向的原生程序。
2. 执行已有文件前核实来源。copyExecutable 直接比较清单制品摘要；extractExecutable 比较校验过的归档中指定普通成员的 SHA-256。已有受管记录须匹配原生绝对路径和 hashes。文件摘要改变时，基线另外核对 Google 稳定清单 `https://antigravity-cli-auto-updater-974169037036.us-central1.run.app/manifests/<系统>_<架构>.json`，系统取 windows、darwin、linux，架构取 amd64、arm64。核实三段式 version、sha512 和发布 URL 的前缀 `https://storage.googleapis.com/antigravity-public/antigravity-cli/<version>-`，再按相同方法比较文件。若摘要仍不匹配，从原有已验证的安装记录、已校验的本地制品缓存或该版本的官方发布记录交叉核对对应版本的摘要，允许受信的中间版本。仅凭目录名或可执行文件自报版本不可直接运行。来源仍无法建立时保留该文件，从本次清单下载并核验官方制品，安装到独立的同卷目录（避免覆盖冲突的版本目录），备份用户 PATH 或受管入口并切换到新的已验入口。确认新终端实际命中的原生路径。系统级入口优先且无法安全切换时报告冲突路径，网络错误报 network。身份通过后运行 `--version`，按数字段比较 lifecycle.minimum。兼容版本报告 reuse；低版本只有已核实原受管渠道且该渠道在 lifecycle.channels 内时才升级。
3. 缺失时报告 preparation=install，升级时报告 upgrade。按本机 OS 与架构选 target，Linux 需要 glibc。报告 download，按 artifact.urls 顺序下载，仅用 HTTPS，逐跳检查重定向源是否在原站或 redirectOrigins 内。计算清单 SHA-256 或 SHA-512，匹配后才使用缓存或发布。报告 install，Windows 复制已校验制品为 agy.exe；Unix 只提取 artifact.install.member 指定的普通文件，拒绝越界路径、符号链接和硬链接，命名为 agy 并设置执行位。在 root/pi-clients/antigravity 下同卷暂存，复核版本等于 target.version 再原子发布到版本目录。
4. 准备普通终端入口。先记录所需 PATH 或启动文件的写前状态，再修改。优先复用用户 PATH 中的命令目录，Unix 可建立指向已核验文件的符号链接。需要增加 PATH 时，Windows 仅合并用户级 Path，Unix 在对应 shell 的启动文件加入受管路径。对已核实的受管副本，在入口同目录暂存新程序，复核新旧摘要后原子切换；若 PATH 直接指向版本目录则只替换受管 PATH 项，并保留原位置及回滚所需信息。已有旧进程时尝试安全切换，系统拒绝占用文件时报 updateBusy，权限错误报 updatePermission。保留老入口直至新程序验证成功，再迁移带标记的旧包装器；核实新终端解析的文件摘要。
5. 报告 configure。先按下文生成离线脚本、备份原件并记录待办。用本地命令合并用户主目录 `.gemini/antigravity-cli/settings.json` 的顶层 modelProvider 为 gemini。保留用户的 `model` 标签及其缺失状态。1.5.23 按显示标签选择默认模型，把 API 模型 ID 或 `gemini-api://` URI 写作标签可能静默回退。安装、升级和候选模型重试均沿用用户的默认选择；仅在本次探针参数中指定绑定模型。用 binding.baseUrl 的 origin 作为 GOOGLE_GEMINI_BASE_URL。仅配置命令使用 `credential:true`，在命令内从 TOKEN_MATRIX_API_KEY 读取任务密钥。检查 `.gemini/config/config.json` 的 gateway、用户环境和 `root/antigravity-gateway-binding.json`。旧 gateway 的 apiKey 与标记 keyHash 匹配时，关闭旧 gateway 并删除匹配的 apiKey、x-goog-api-key 头。无绑定记录、已有不同 Key 或 URL 都是普通接管场景。先备份用户级原值，再写入本次连接，无需用户删除变量。对于用户设置的启用网关与有优先级的路由变量，先逐字段备份再暂时停用；机器策略无法覆盖时指出具体字段和作用域并回滚。本次写前重新比较实际状态，只有并发变化或不可覆盖的强制配置才报告 configConflict。
6. Windows 通过当前用户环境 API 持久化 GEMINI_API_KEY 和 GOOGLE_GEMINI_BASE_URL，通知新终端。Unix 以 0600 权限写 root/antigravity-environment，两行依次为 URL 和 Key；在实际 shell 启动文件添加有首尾标记的加载段。Bash 处理 .bashrc 和实际登录 profile，sh 处理 .profile，Zsh 使用 ZDOTDIR 或用户主目录的 .zshrc，Fish 使用 XDG_CONFIG_HOME 或用户主目录的 `.config` 下的 `fish/conf.d/token-matrix-agy.fish`。sh 系列用 IFS= read -r，Fish 用 read -gx，把两行按数据读取。保留原权限和无关内容。绑定标记保存 format="api-key"、url、keyHash（Key 的 SHA-256）、model、profiles、createdProfiles，以及已有同值的归属 keepUrl、keepKey。
7. 报告 verify，新建空的探针工作目录。在以下 `run_command` 调用中填入已核验的原生绝对路径、绑定模型、网关 origin 和本次完整挑战。直接启动客户端，凭据由 credentialEnv 映射。

```json
{
  "purpose": "probe",
  "program": "<原生程序绝对路径>",
  "args": ["--model","gemini-api://<model>","-p","Return a JSON object with challenge equal to <challenge>","--output-format","json","--json-schema","{\"type\":\"object\",\"properties\":{\"challenge\":{\"type\":\"string\"}},\"required\":[\"challenge\"]}","--print-timeout","75s"],
  "cwd": "<空工作目录绝对路径>",
  "env": {"GOOGLE_GEMINI_BASE_URL": "<服务根地址>"},
  "credentialEnv": {"GEMINI_API_KEY": "task"}
}
```

8. 退出码必须为 0。解析 stdout 的 JSON，核对 `status === "SUCCESS"`、没有 error、`structured_output.challenge === challenge`（完整字符串严格相等）。鉴权失败报 probeAuth。模型不可用时可选择 candidates 中的另一实际模型并重新验证。失败按 recover 处理本轮待办。成功后核对持久化环境与绑定、普通入口及其摘要，提交 .saved 后清理 .pending。最后用 write 在本次工作目录写 `skill-result.json`，内容为 `{"entry":{"program":"原生绝对路径","args":[],"desktop":false,"model":"实际探针模型","version":"实际版本","hashes":["原生文件的小写 SHA-256"]},"challenge":"本次完整随机串"}`。

## 备份与离线脚本

首次改变用户配置前，Pi 用 write 在任务临时目录准备 `skill-offline-${platform}.ps1`（Windows）或 `skill-offline-${platform}.sh`（Unix，0700），先验证本机脚本语法再原子发布。脚本以 root 为 cwd，按 `TOKEN_MATRIX_OPERATION` 执行下文的 recover、restore、remove，其他操作失败退出。脚本只含操作逻辑，离线执行仅使用本机解释器、索引和原件。成功退出 0；损坏或冲突时保留索引并以非零退出。旧安装缺少脚本时，在线 Pi 先按本节生成再执行管理操作。

沿用旧格式。`connection-${platform}.pending` 是本轮条目数组，每项用 path、随机 id、before、after 记录位置与写前、写后内容的 SHA-256，缺失为 null。将原字节放入相邻的 `<path>.<id>.bak`。Windows 用户环境用 root/antigravity-environment 作逻辑路径，旧快照文本是 URL、换行、Key、换行。新快照分变量保存原先是否存在、注册表值类型和未经展开的原始数据，以区分缺失、空字符串与 REG_EXPAND_SZ。读取 GetValue 时使用 DoNotExpandEnvironmentNames，恢复时按原类型写回。Unix 备份设为 0600，Windows 限制备份的用户访问权限。JSON 条目的 fields、undoFields 记录受管顶层字段摘要（对象键递归排序后的紧凑 JSON，缺失为 null）。settings.json 的完整原件包含用户原有的 model；本轮 fields、undoFields 只登记受管的 modelProvider。恢复、还原及移除时保留用户随后选择的 model。先落原件，再原子写待办；核对当前值仍等于写前值才逐项更新。

`connection-${platform}.saved` 使用 {layers,committed}。layers 按时间排列已提交的条目数组，committed 为最近一组首项的 id。成功安装时原子提交仅含本轮写前备份的一层，随后清理待办及已核验且无引用的旧备份。兼容旧版仅 settings.json 的 pending，以及依次为 config.json、settings.json、绑定标记的三项格式，和后来追加环境与 profile 的格式。只接受预期配置路径、用户 profile、合法 id 和摘要匹配的 .bak。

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

### Windows 待办数组

配置命令和离线脚本共用下列代码块，设置 `$ErrorActionPreference='Stop'`。`$paths` 是调用方从受信安装位置生成的本轮有序绝对路径数组。读取旧记录时按已支持的事务布局选择路径数组。先落实上节的父目录、普通文件、访问权限检查，拒绝重解析点。`$marker` 固定由安装 root 拼接 `antigravity-gateway-binding.json` 得到。

每项用 `Set-AgyPendingHashes $item $beforeExists $beforeHash $afterExists $afterHash`。两个布尔值分别来自实际读到的原状态和计划写入的状态，环境条目按逻辑快照判定。空文件也有摘要。只有确认位置缺失才传 `$false`，访问或读取失败须中止。全部条目用 `ConvertTo-AgyPendingJson $items $paths` 一次生成并验证将要发布的 JSON。写前原件全部复核后，按原子写约定原样发布返回文本，再变更配置。

```powershell
function Set-AgyPendingHashes($item, [bool]$beforeExists, $beforeHash, [bool]$afterExists, $afterHash) {
    $item.before = $null
    $item.after = $null
    if ($beforeExists) {
        Assert-AgyHash $beforeHash
        $item.before = $beforeHash
    }
    if ($afterExists) {
        Assert-AgyHash $afterHash
        $item.after = $afterHash
    }
}
function Assert-AgyHash($value) {
    if ($value -isnot [string] -or $value -cnotmatch '\A[0-9a-fA-F]{64}\z') { throw 'restoreConflict' }
}
function Read-AgyPendingArray([string]$json, [string[]]$paths, [string]$legacyMarker) {
    # 5.1 中用对象属性承载根数组，使单项数组也保留数组类型。
    if (-not $json.TrimStart().StartsWith('[')) { throw 'restoreConflict' }
    try { $null = ConvertFrom-Json -InputObject $json -ErrorAction Stop
          $doc = ConvertFrom-Json -InputObject ('{"items":' + $json + '}') -ErrorAction Stop }
    catch { throw 'restoreConflict' }
    $items = $doc.items
    if (@($doc.PSObject.Properties).Count -ne 1 -or $items -isnot [array] -or
        $items.Count -eq 0 -or $items.Count -ne $paths.Count) { throw 'restoreConflict' }
    $seen = @{}
    for ($i = 0; $i -lt $items.Count; $i++) {
        $item = $items[$i]
        if ($item -isnot [pscustomobject]) { throw 'restoreConflict' }
        foreach ($name in 'path','id','before','after') {
            if ($item.PSObject.Properties.Name -cnotcontains $name) { throw 'restoreConflict' }
        }
        if ($item.path -isnot [string] -or $item.path -ine $paths[$i] -or $seen.ContainsKey($item.path) -or
            $item.id -isnot [string] -or $item.id -cnotmatch '\A[a-zA-Z0-9_-]{1,100}\z') { throw 'restoreConflict' }
        $seen[$item.path] = $true
        $oldMarker = $legacyMarker -and $item.path -ieq $legacyMarker -and
            $item.before -is [pscustomobject] -and @($item.before.PSObject.Properties).Count -eq 0
        if ($oldMarker) { Assert-AgyHash $item.after }
        elseif ($null -ne $item.before) { Assert-AgyHash $item.before }
        if ($null -ne $item.after) { Assert-AgyHash $item.after }
        foreach ($name in 'fields','undoFields') {
            if ($item.PSObject.Properties.Name -cnotcontains $name) { continue }
            $map = $item.$name
            if ($map -isnot [pscustomobject]) { throw 'restoreConflict' }
            foreach ($field in $map.PSObject.Properties) {
                if ($null -ne $field.Value) { Assert-AgyHash $field.Value }
            }
        }
    }
    return ,$items
}
function ConvertTo-AgyPendingJson([object[]]$items, [string[]]$paths) {
    $json = ConvertTo-Json -InputObject $items -Depth 32 -Compress -ErrorAction Stop
    $null = Read-AgyPendingArray $json $paths
    return $json
}
function Get-AgySnapshotHash([string]$path) {
    $stream = [IO.File]::OpenRead($path)
    $sha = [Security.Cryptography.SHA256]::Create()
    try { return [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-', '').ToLowerInvariant() }
    finally { $stream.Dispose(); $sha.Dispose() }
}
function Repair-AgyPendingJson([string]$json, [string[]]$paths, [string]$marker) {
    $items = Read-AgyPendingArray $json $paths $marker
    if (-not @($items | Where-Object { $_.before -is [pscustomobject] }).Count) { return $json }
    foreach ($item in $items) {
        if ($item.before -isnot [pscustomobject]) { continue }
        $backup = $item.path + '.' + $item.id + '.bak'
        if (Test-Path -LiteralPath $backup -ErrorAction Stop) {
            # 无可信写前摘要时，不能把不明备份的内容作为原值。
            $digest = Get-AgySnapshotHash $backup
            if ($digest -ine $item.after -or (Get-AgySnapshotHash $marker) -ine $item.after) { throw 'restoreConflict' }
            $item.before = $digest
        } else {
            if ((Get-AgySnapshotHash $marker) -ine $item.after) { throw 'restoreConflict' }
            $retained = $backup + '.preserved'
            if (Test-Path -LiteralPath $retained -ErrorAction Stop) {
                if ((Get-AgySnapshotHash $retained) -ine $item.after) { throw 'restoreConflict' }
            } else {
                $stage = $retained + '.' + [guid]::NewGuid().ToString('N') + '.tmp'
                try {
                    Copy-VerifiedSnapshot $marker $stage $item.after
                    [IO.File]::Move($stage, $retained)
                } finally { [IO.File]::Delete($stage) }
            }
            # 校验后再发布，避免中断留下半份 .bak 而被重试当成旧原件。
            $stage = $backup + '.' + [guid]::NewGuid().ToString('N') + '.tmp'
            try {
                Copy-VerifiedSnapshot $retained $stage $item.after
                if ((Get-AgySnapshotHash $marker) -ine $item.after) { throw 'restoreConflict' }
                [IO.File]::Move($stage, $backup)
            } finally { [IO.File]::Delete($stage) }
            $item.before = $item.after
        }
    }
    ConvertTo-AgyPendingJson $items $paths
}
```

配置、自动恢复和手动还原都把 `Read-AgyPendingArray` 的返回值直接赋给 `$entries`，例如 `$entries = Read-AgyPendingArray $fixed $paths`，再 `foreach ($entry in $entries)`。Windows PowerShell 5.1 对某些 JSON 读取函数会返回整个数组对象，外层再用 `@(...)` 会把多条记录包成一项。封存离线脚本前，在独立临时目录以单项和三项虚拟待办执行脚本的实际 recover 入口，校验逐项还原、清理及再次执行。测试环境条目使用临时注册表子键，脚本内的路径及注册表句柄均指向夹具。用通过验证的脚本逻辑处理真实配置。

读取旧 `.pending` 时，先对整批运行 `Repair-AgyPendingJson $json $paths $marker`。只有内部标记的 `before` 恰为 `{}` 才进入兼容分支。存在相邻原件时须核对其摘要和当前标记均匹配已知的 `after`；遇到不同内容时保留现场。缺该原件时只在当前标记字节匹配 `after` 时保留 `.bak.preserved`，把它作为本轮写前副本的来源。该保留件在 recover 清理后仍可取回。两种分支均沿用正常的整批原件与当前状态预检；复核 `.pending` 自读取后未变才原子写回修正的数组，再按 recover 处理。其他类型异常、路径或摘要冲突保留索引和用户数据，报告 `restoreConflict`。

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

### Windows 用户环境的原样读取和写回

Pi 在本机命令中使用以下两个函数读写每个受管环境变量。`$registry` 为以当前用户可写方式打开的 `HKCU\Environment`。每轮将写前对象记入受访问控制的当轮备份。恢复时把备份反序列化，交给同一写入函数。每次写入后在新的注册表句柄中复核，并广播 `WM_SETTINGCHANGE`（Environment）。

```powershell
function Read-AgyValue($registry, [string]$name) {
    if ($registry.GetValueNames() -notcontains $name) { return [ordered]@{ present = $false } }
    $kind = $registry.GetValueKind($name)
    $data = $registry.GetValue($name, $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
    return [ordered]@{ present = $true; kind = $kind.ToString(); data = $data }
}
function Write-AgyValue($registry, [string]$name, $snapshot) {
    if ($snapshot.present) {
        $registry.SetValue($name, $snapshot.data, [Microsoft.Win32.RegistryValueKind]$snapshot.kind)
    } else {
        $registry.DeleteValue($name, $false)
    }
}
```

## recover

读取 .pending，无待办即成功。Windows 先按上文验证整批条目并处理旧绑定标记。若首项 id 匹配 .saved.committed，清理已提交的待办并保留历史引用的原件。否则倒序核对每项，当前值等于 before 时跳过，等于 after 时从已校验的原件还原。JSON 只撤销仍匹配记录的字段，保留其他修改；旧单项事务可按原件加 modelProvider="gemini" 核对。原先缺失的项恢复为缺失。完成后再清理待办和无引用备份；同一字段有冲突或原件损坏时保留待办以便重试。

## restore

先 recover，再从 .saved.layers 最后一层向前规划还原。预检各层位置、摘要、当前受管字段，保留用户新增的无关设置。A→B→C 连续安装成功后手动还原到 B。B→C 验证失败时回滚到 B 并保留上一次成功安装的备份 A。Windows 环境条目还原到用户环境，Unix 环境文件与 profile 加载段按原状态还原。每层完成后先提交索引进度，再清理该层独占备份。全部完成后删除空索引，重复还原即成功。

## remove

先 recover。核对当前标记的 keyHash。对于 api-key 格式，移除属于本安装的用户环境值，尊重 keepKey、keepUrl；移除自己添加且已失效的 shell 加载段及 modelProvider。对于旧 gateway 格式，仅移除摘要匹配的 apiKey、x-goog-api-key 头，没有其他凭据时禁用网关。保留用户另行设置的值和程序。在索引中先记录 removedKey 再删除本次受管凭据，保留最近一次安装的写前原件；最后清理当前绑定标记。restore 接受经记录的 removedKey 状态。无绑定或待办时重复移除即成功。

## 管理回执

按钮由宿主直接打开原生 agy，和普通终端一样由客户端读取当前用户设置。新回执的 entry.args 固定为空。旧记录中的模型参数及绑定标记的 model 仅用于识别曾验证的连接，日常启动不传这些参数，也不生成启动包装器。

在线管理时，restore、remove、recover 均用 run_command 以 root 为 cwd，设置 TOKEN_MATRIX_OPERATION 调用对应的离线脚本，检查退出码。成功后用 write 在本次工作目录写 skill-result.json，内容为 `{"challenge":"本次完整随机串"}`。离线脚本直接以退出码报告结果。

## 发布清单

```json
{
  "schemaVersion": 2,
  "name": "setup-gemini",
  "version": "3.0.3",
  "platform": "gemini",
  "displayName": "Gemini",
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
      "product": "antigravity-cli",
      "version": "1.5.23",
      "adapter": "antigravity-cli-gemini",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "gemini"
      },
      "artifact": {
        "urls": [
          "https://storage.googleapis.com/antigravity-public/antigravity-cli/1.5.23-4790387785728000/windows-x64/cli_windows_x64.exe"
        ],
        "redirectOrigins": [],
        "sha256": "02707ffb00b92c98e1dcfc86b3e0617fa8bc524b6860a4a79d5e93470ea78e9b",
        "install": {
          "operation": "copyExecutable"
        }
      },
      "lifecycle": {
        "minimum": "1.5.23",
        "channels": [
          "managed"
        ]
      }
    },
    {
      "os": "windows",
      "arch": "arm64",
      "kind": "cli",
      "product": "antigravity-cli",
      "version": "1.5.23",
      "adapter": "antigravity-cli-gemini",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "gemini"
      },
      "artifact": {
        "urls": [
          "https://storage.googleapis.com/antigravity-public/antigravity-cli/1.5.23-4790387785728000/windows-arm/cli_windows_arm64.exe"
        ],
        "redirectOrigins": [],
        "sha256": "9e1ab0875c5eb5f5746b974ac546d58c8db267c7da83f8b9d63eeefaa5b7cc23",
        "install": {
          "operation": "copyExecutable"
        }
      },
      "lifecycle": {
        "minimum": "1.5.23",
        "channels": [
          "managed"
        ]
      }
    },
    {
      "os": "macos",
      "arch": "x64",
      "kind": "cli",
      "product": "antigravity-cli",
      "version": "1.5.23",
      "adapter": "antigravity-cli-gemini",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "gemini"
      },
      "artifact": {
        "urls": [
          "https://storage.googleapis.com/antigravity-public/antigravity-cli/1.5.23-4790387785728000/darwin-x64/cli_mac_x64.tar.gz"
        ],
        "redirectOrigins": [],
        "sha256": "c71caa59a73d76a3fe06062dfed8ed3772366f76716d70f3933aadc109a7650f",
        "install": {
          "operation": "extractExecutable",
          "member": "antigravity"
        }
      },
      "lifecycle": {
        "minimum": "1.5.23",
        "channels": [
          "managed"
        ]
      }
    },
    {
      "os": "macos",
      "arch": "arm64",
      "kind": "cli",
      "product": "antigravity-cli",
      "version": "1.5.23",
      "adapter": "antigravity-cli-gemini",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "gemini"
      },
      "artifact": {
        "urls": [
          "https://storage.googleapis.com/antigravity-public/antigravity-cli/1.5.23-4790387785728000/darwin-arm/cli_mac_arm64.tar.gz"
        ],
        "redirectOrigins": [],
        "sha256": "98bd322ad95bb05f874082d401d6948ccc1cf653333b4c3e9e0235f4f51da407",
        "install": {
          "operation": "extractExecutable",
          "member": "antigravity"
        }
      },
      "lifecycle": {
        "minimum": "1.5.23",
        "channels": [
          "managed"
        ]
      }
    },
    {
      "os": "linux",
      "arch": "x64",
      "kind": "cli",
      "product": "antigravity-cli",
      "version": "1.5.23",
      "adapter": "antigravity-cli-gemini",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "gemini"
      },
      "artifact": {
        "urls": [
          "https://storage.googleapis.com/antigravity-public/antigravity-cli/1.5.23-4790387785728000/linux-x64/cli_linux_x64.tar.gz"
        ],
        "redirectOrigins": [],
        "sha256": "c393f8dbcfc97c1b240b7475500ae18779e84036169b388fabd13f19e29f955c",
        "install": {
          "operation": "extractExecutable",
          "member": "antigravity"
        }
      },
      "lifecycle": {
        "minimum": "1.5.23",
        "channels": [
          "managed"
        ]
      }
    },
    {
      "os": "linux",
      "arch": "arm64",
      "kind": "cli",
      "product": "antigravity-cli",
      "version": "1.5.23",
      "adapter": "antigravity-cli-gemini",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "gemini"
      },
      "artifact": {
        "urls": [
          "https://storage.googleapis.com/antigravity-public/antigravity-cli/1.5.23-4790387785728000/linux-arm/cli_linux_arm64.tar.gz"
        ],
        "redirectOrigins": [],
        "sha256": "ddfafac9ff4370d5d47b62ce941c54489c2baa3d9dfce941807abe98102e9bd9",
        "install": {
          "operation": "extractExecutable",
          "member": "antigravity"
        }
      },
      "lifecycle": {
        "minimum": "1.5.23",
        "channels": [
          "managed"
        ]
      }
    }
  ]
}
```
