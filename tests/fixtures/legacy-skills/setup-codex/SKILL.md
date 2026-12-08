---
name: setup-codex
description: 在安装助手中按任务操作准备和验证 Codex，移除受管凭据、还原用户配置或恢复中断的安装。
---

# 准备 Codex Desktop

本清单覆盖 Windows 和 macOS 的 x64、arm64。桌面产品当前以 ChatGPT 的名称发布，包身份沿用 Codex。目标版本、架构和产品身份见任务中的 `target`；Linux 暂无本地发布目标。

用 `read` 读取本次任务工作目录中的 `setup-context.json`。从 `operation` 选择 install、restore、remove 或 recover，只执行本次操作。`root` 是绝对应用数据目录，与任务工作目录分别使用。安装时核对 `platform`、`target` 的产品、系统和架构，使用 `binding` 的网关、协议和模型；备用模型只能取自 `candidates`。还原、移除和中断恢复只需要平台、root 和本地记录。`challenge` 是宿主为本次任务产生的单行随机串。

由 Pi 用 `read`、`write`、`edit` 准备无密钥的本地脚本，用 `run_command` 分步执行。Windows 用 PowerShell，Unix 用 sh，动态路径、模型和参数通过结构化数据和参数数组传递。`setup_progress` 和 `setup_failure` 只用于 UI 回执。失败时先按下文回滚，向 UI 报告具体阶段和工具支持的原因，保留可重试记录。每次都以本次命令退出码和新结果为准。

密钥只在 **install 的配置命令**设置 `credential:true` 时从环境变量 `TOKEN_MATRIX_API_KEY` 注入。该命令在本地进程内取值、合并、备份并写回，全程无输出。禁止用 `read` 读取配置、备份或密钥，禁止把这些内容传给模型、子进程、参数、脚本文本、回执或日志。检查和恢复也使用本地无输出命令，仅暴露成功状态或脱敏错误类别。

离线恢复脚本先在任务临时目录中完成编辑、语法检查，并以独立空目录作为工作目录试运行 recover。草稿失败时就地修正并复测；通过后一次性原子发布到 root 的固定路径，本轮后续步骤复用已封存的脚本。
下载制品第一次与清单摘要不符时，丢弃本次临时副本，在本任务内从清单允许的来源重新下载一次到全新路径，独立计算并核对清单中的原摘要。再次不符则停止使用该制品并报告 digestMismatch。

## install · 准备 Codex

1. `setup_progress` 报告 `phase=detect`。按 `target.kind` 识别 Desktop 或 CLI。桌面目标对照 `target.lifecycle.desktop` 的 package、publisher、application、executable。版本按数字分段比较，范围为 lifecycle.minimum 至 maximum，缺省边界取 target.version。兼容实例报告 `preparation=reuse`，低版本沿已确认的原渠道报告 `phase=upgrade, preparation=upgrade`，缺失时报告 `phase=download, preparation=install`，开始安装时报告 `phase=install`。已超上限、身份冲突、渠道没有目标版本时保留原安装并报告原因。
2. Windows Desktop 通过 `Get-AppxPackage` 查找唯一匹配 `PackageFamilyName` 的当前用户包，核实 Publisher、架构、安装目录和版本（四段版仅去掉末段 `.0`）。从 `Get-AppxPackageManifest` 检查 `Id=App` 的 Executable 是 `app/<清单 executable>`，解析 GUI 和 `app/resources/codex.exe`，均须为同一包内的普通文件。安装或升级前从 `https://displaycatalog.mp.microsoft.com/v7.0/products` 按 Store ID、market、languages 查询 `DisplaySkuAvailabilities[].Sku.Properties.Packages`，核对 PackageFamilyName、Architectures 和 PackageFullName 中的目标版本。用 `winget install` 或 `winget upgrade`，指定 `--id <package> --exact --source msstore --accept-source-agreements --accept-package-agreements --disable-interactivity`。成功后重新读取注册和 manifest，以实际安装结果验收。
3. macOS Desktop 查 `/Applications`、`~/Applications` 和实际 Homebrew appdir 中的应用。多个来源返回同一 app 时按 bundle 的真实路径和文件系统身份去重；不同位置的独立副本即使签名和版本相同也分别保留，升级前确认普通启动入口对应的 bundle 和渠道归属。用 `plutil` 核对 Info.plist 的 CFBundleIdentifier、CFBundleExecutable、CFBundleShortVersionString，用 `codesign --verify --strict`、Apple anchor 和证书 `subject.OU` 核实 Team ID。解析 `Contents/MacOS/<executable>` 与同包 `Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex`（旧包允许 `Contents/Resources/codex`）；二者真实路径须在已核验包内。升级前用 `brew list --cask` 核实同一 app 归属。用 `brew info --json=v2 --cask homebrew/cask/<package>` 核对 cask、当前架构、版本、SHA-256 与 `https://persistent.oaistatic.com/codex-app-prod/` 来源，通过 `brew install --cask` 或 `brew upgrade --cask --greedy` 获取已校验制品。完成后重新核验实际安装路径、签名和版本。当前开发清单无 Linux Desktop 目标。
4. 仅当发布目标为 CLI，检查 PATH、npm 全局 prefix、`root/bin` 和旧受管 `root/clients` 记录。核对 `@openai/codex` 包的 `package.json`、bin、`npm ls --global --long --json --prefix <原前缀>` 的原路径、普通入口与真实 Node。原渠道 npm 升级使用原 prefix 和清单精确版本。受管 CLI 用 `artifact.urls`、允许的 `redirectOrigins` 下载 HTTPS 制品，逐跳校验 origin；只复用 SHA-256 匹配的缓存。按 `artifact.install` 在同卷临时目录复制普通文件或提取指定成员，拒绝越界、链接、特殊文件；包入口按包名、bin 与清单运行时核对。`target.runtimes` 中每个所需运行时同样识别、下载并校验。实测 `--version` 后发布到 `root/pi-clients/codex/<版本>` 并提供普通 `codex` 入口，保留未知同名安装。仅按需合并当前用户 PATH，验证普通入口。JS 入口分别记录 Node 与 script，原生入口记录程序自身。

### Codex 用户配置

按下节事务修改 `CODEX_HOME/config.toml`，缺省为 `~/.codex/config.toml`；若桌面清单声明 `configDirectory`，使用用户主目录下该单个目录，探针和 GUI 均须使用这份配置。用本地 TOML 解析器合并字段，尽量保留无关行、注释和其他 provider。配置顶层 `model_provider = "OpenAI"`，`model` 与 `review_model` 设为所选模型，设置 `web_search = "live"`、`disable_response_storage = true`、`network_access = "enabled"`。Windows 加 `windows_wsl_setup_acknowledged = true`。在 `[model_providers.OpenAI]` 写 `name = "OpenAI"`、`base_url` 为绑定网关的 `/v1` 地址、`model_catalog_url` 为其 `/models` 地址、`wire_api = "responses"`、`requires_openai_auth = false`、`experimental_bearer_token` 为注入的 Key、`http_headers = { "x-openai-actor-authorization" = "local-image-extension" }`；清除该 provider 下旧的 `auth`、`env_key`、`env_http_headers`、`aws`。在 `[features]` 启用 `api_key_model_discovery`、`image_generation` 和 `goals`。保留独立的用户 `auth.json`。remove 的凭据路径是 `["model_providers","OpenAI","experimental_bearer_token"]`。

Windows 在设备核验完成后立即报告 `phase=configure`（复用时带 `preparation=reuse`），再检查文件和备份。用户目录或现有 `config.toml` 的继承 ACL 可能允许本机 `CodexSandboxUsers` 读取。已有只读 ACE、旧 token、其他未选中的 provider 或独立 `auth.json` 均是正常接管场景。先以可恢复事务保存原件，再覆盖受管字段；不要用父目录是否向其他身份授予读取作为失败条件。目录或文件确实不能安全写入、来源路径被重定向、普通用户以外的不受信主体可替换文件时，报告 `profileWrite`。`configConflict` 只用于已观察到的并发配置变更或实际覆盖本次连接的强制策略。

### 已安装实例的配置命令

设备核验时一并确定配置目录、可用的本地 TOML 运行时和两个入口摘要。命中兼容版本即报告 `phase=configure, preparation=reuse`，跳到配置事务。一次准备无密钥的事务驱动，按下列边界调用，同一轮不逐字段调用 `edit` 或重新生成脚本。

- 在任务目录从 `active-skill/SKILL.md` 按首行 `# codex_toml.py` 提取下面完整代码块（UTF-8 读取并统一换行后，取 `markdown.split("\n# codex_toml.py\n", 1)[1].split("\n" + chr(96)*3, 1)[0]`），复用后文同平台的快照函数。安装和离线入口共用这份字段逻辑。离线入口需将所用代码内嵌在已校验的脚本中，在真实 root 完成 recover 后才进入带凭据的命令。
- `run_command(purpose=configure, credential=true)` 直接运行配置进程。它从 `setup-context.json` 读取 `binding`，一次完成路径复核、解析、计算改动、私有备份、发布 pending、原子替换和写后校验。Windows 私有暂存和发布使用后文的 DACL 语义。使用 Python 驱动时可在先前无凭据的准备命令中以 `New-CodexPrivateStream` 独占创建本轮空暂存文件，关闭后记下文件身份。配置进程以无截断方式打开，复核句柄身份和私有权限后再写入并以 `os.replace` 同卷发布。所有含密钥的计算和文件 I/O 均在该进程内完成。捕获解析和写入异常，仅返回脱敏错误类别。
- 单独直接调用客户端探针。成功后用一次无凭据命令复核原件、入口和配置，提交 saved 并清理。失败走 recover。候选模型重试沿用同一驱动，仅更改结构化模型参数。

下面的内存函数使用 Python 3.11+ 标准库。`configure_toml` 的入参依次为原文件 UTF-8 文本（缺失时传空串）、本次 binding、环境注入的 Key 和是否 Windows，返回待写文本与 `keyFields`。保留原始字节用于整文件恢复。`restore_toml` 用已校验快照和当前文本合并还原。对于点键、内联父表、多行值等布局，若快速编辑器无法确认结果，函数转用本机已核验的 `tomlkit`。若设备使用其他本地 TOML 编辑器，按同一字段表和事务步骤合并。解析器与依赖在离线脚本中使用已核验的本机路径。

```python
# codex_toml.py
import copy
import hashlib
import json
import re
import tomllib

PROVIDER = ('model_providers', 'OpenAI')
TOKEN = (*PROVIDER, 'experimental_bearer_token')


def compact(value):
    return json.dumps(value, sort_keys=True, ensure_ascii=False, separators=(',', ':'))


def digest(value):
    return None if value is None else hashlib.sha256(compact(value).encode()).hexdigest()


def field(doc, path):
    for part in path:
        if not isinstance(doc, dict):
            raise ValueError('profileWrite')
        if part not in doc:
            return None
        doc = doc[part]
    return doc


def literal(value):
    if isinstance(value, dict):
        return '{' + ', '.join(literal(k) + ' = ' + literal(v) for k, v in value.items()) + '}'
    if isinstance(value, list):
        return '[' + ', '.join(map(literal, value)) + ']'
    return compact(value).replace('\x7f', '\\u007f')


def edit_lines(text, doc, changes):
    # 整份解析后才定位普通单行赋值。写前再次解析并比对所有字段。
    expected = copy.deepcopy(doc)
    groups = {}
    for path, value in changes.items():
        parent = expected
        for part in path[:-1]:
            parent = parent.setdefault(part, {})
        if value is None:
            parent.pop(path[-1], None)
        else:
            parent[path[-1]] = value
        groups.setdefault(path[:-1], {})[path[-1]] = value
    if not groups:
        return text
    if '\'\'\'' in text or '"""' in text:
        raise ValueError('useTomlEditor')
    newline = '\r\n' if '\r\n' in text else '\n'
    lines = []
    section = ()

    def flush():
        for key, value in groups.pop(section, {}).items():
            if value is not None:
                if lines and not lines[-1].endswith('\n'):
                    lines.append(newline)
                lines.append(f'{key} = {literal(value)}{newline}')

    for line in text.splitlines(keepends=True):
        if line.lstrip().startswith('['):
            flush()
            header = re.fullmatch(r'\s*\[([\w.-]+)\]\s*(?:#.*)?', line.rstrip('\r\n'))
            section = tuple(header[1].split('.')) if header else None
        assignment = re.match(r'^\s*([\w-]+)\s*=', line)
        if section and any(section[:len(p)] == p for p in changes):
            continue
        if assignment and assignment[1] in groups.get(section, {}):
            continue
        lines.append(line)
    flush()
    for section in list(groups):
        lines.append(newline + '[' + '.'.join(section) + ']' + newline)
        flush()
    result = ''.join(lines)
    try:
        actual = tomllib.loads(result)
    except tomllib.TOMLDecodeError:
        raise ValueError('useTomlEditor') from None
    # TOML 布尔、整数和浮点必须区分类型。
    if repr(sorted_tree(actual)) != repr(sorted_tree(expected)):
        raise ValueError('useTomlEditor')
    return result


def sorted_tree(value):
    if isinstance(value, dict):
        return {k: sorted_tree(value[k]) for k in sorted(value)}
    if isinstance(value, list):
        return list(map(sorted_tree, value))
    return value


def edit_fields(text, doc, changes):
    try:
        return edit_lines(text, doc, changes)
    except ValueError as error:
        if str(error) != 'useTomlEditor':
            raise
    # 复杂布局使用探测阶段核验过的本地 tomlkit。
    import tomlkit
    document = tomlkit.parse(text)
    for path, value in changes.items():
        parent = document
        for part in path[:-1]:
            if part not in parent:
                parent[part] = tomlkit.table()
            parent = parent[part]
        if value is None:
            parent.pop(path[-1], None)
        else:
            parent[path[-1]] = value
    return tomlkit.dumps(document)


def configure_toml(text, binding, key, windows):
    model = binding['model']
    if not model or not key:
        raise ValueError('profileWrite')
    base = binding['baseUrl'].rstrip('/').removesuffix('/v1') + '/v1'
    desired = {(k,): v for k, v in dict(model_provider='OpenAI', model=model,
        review_model=model, web_search='live', disable_response_storage=True, network_access='enabled').items()}
    if windows:
        desired[('windows_wsl_setup_acknowledged',)] = True
    provider = dict(name='OpenAI', base_url=base, model_catalog_url=base + '/models',
        wire_api='responses', requires_openai_auth=False, experimental_bearer_token=key,
        http_headers={'x-openai-actor-authorization': 'local-image-extension'},
        auth=None, env_key=None, env_http_headers=None, aws=None)
    desired.update({(*PROVIDER, k): v for k, v in provider.items()})
    desired.update({('features', k): True for k in ('api_key_model_discovery', 'image_generation', 'goals')})
    doc = tomllib.loads(text)
    changes = {p: v for p, v in desired.items() if digest(field(doc, p)) != digest(v)}
    fields = {compact(p): digest(v) for p, v in changes.items()}
    fields[compact(TOKEN)] = digest(key)
    return edit_fields(text, doc, changes), fields


def restore_toml(text, original, fields, removed_key=False):
    doc, before = tomllib.loads(text), tomllib.loads(original)
    changes = {}
    for encoded, after in fields.items():
        path = tuple(json.loads(encoded))
        current, old = field(doc, path), field(before, path)
        if digest(current) == digest(old):
            continue
        if digest(current) != after and not (removed_key and path == TOKEN and current is None):
            raise ValueError('restoreConflict')
        changes[path] = old
    # 仅收起本轮新建且还原后会为空的表。用户后来加入的兄弟字段保留。
    for parent in (PROVIDER, ('model_providers',), ('features',)):
        table = field(doc, parent)
        if table and isinstance(table, dict) and field(before, parent) is None and all(
                (*parent, k) in changes and changes[(*parent, k)] is None for k in table):
            for k in table:
                del changes[(*parent, k)]
            changes[parent] = None
    return edit_fields(text, doc, changes)
```

## 安装事务与离线操作

1. 在第一次改动配置之前，用 `write` 在临时位置生成本机离线恢复脚本，经语法检查后原子发布到 `root/skill-offline-codex.ps1`（Windows）或 `root/skill-offline-codex.sh`（Unix，权限 0700）。脚本从当前工作目录 `root` 打开 `connection-codex.pending` 和 `connection-codex.saved`，只接受环境变量 `TOKEN_MATRIX_OPERATION` 的 `recover`、`remove`、`restore` 三个值。实现下面三个分支，成功退出 0，冲突或损坏非零退出。它必须能在新进程中断网执行，无需 Pi、安装工作目录、账户 Key 或宿主产品脚本；若需解析器，固定已验证的本地运行时绝对路径。更新脚本时确保仍能处理现有记录。在真实 root 执行 recover 后再写配置。
2. `setup_progress(configure)`。以本机的实际配置路径为准，核对旧记录的路径和事务 ID，拒绝意外链接、目录跳转和损坏记录。解析现有配置，文件不存在记为 null，空文件单独保存。先把原始字节写入相邻的独占 `配置路径.<id>.bak`，验证 SHA-256。配置、索引和快照限制为当前用户可访问。通过同目录临时文件原子替换，写前再次核对原值。
3. 兼容旧索引。pending 是事务项数组，saved 含 `layers`（按提交顺序的事务项数组列表）、`committed`（最后提交的 id）及可选 `desktopDirectory`。每项含 `path,id,before,after`，before/after 为文件 SHA-256 或 null。另存 `keyHash`（凭据 UTF-8 原文 SHA-256）、`keyFields`（键为字段路径数组的紧凑 JSON，值为字段值的 SHA-256，字段缺失用 null）。值按旧格式递归排序对象键后用紧凑 JSON 的 UTF-8 字节计算摘要。始终记录凭据路径，其他字段登记实际改动。记录里只存摘要、路径及恢复所需元数据；旧原值只存在受限备份中。
4. 在覆盖配置前原子写 pending。探针通过后复查入口摘要、配置、模型和 keyHash，再原子提交 saved，最后清除本次 pending。每次安装都单独备份本轮写前的实际配置。成功提交时将 saved.layers 原子替换为仅含本轮事务的一层，committed 指向本轮；提交后才清理旧索引独占且路径及摘要已验证的备份。未提交就失败或取消，立即 recover；进程意外退出留给下次 recover。

### 写前原件与还原预检

每轮先列齐本次会改动的位置。对已有文件，使用下面的本机命令把原始字节复制到该轮独占的 `.bak`，重新打开副本并与索引 `before` 比较。原先缺失的文件记录 `before=null`。所有原件通过校验后才发布 `.pending` 和写第一项配置。探针通过时再次从磁盘预检整批原件，然后原子提交仅含本轮的一层 `.saved`。若其中一项丢失或损坏，保留上一轮 `.saved` 和可用原件，报告 `restoreConflict`。

Windows PowerShell 5.1 在本地配置命令和离线脚本中共用下列函数。新建的原件和含密钥的暂存文件必须在创建时就带保护 DACL。用 `New-CodexPrivateStream` 写入合并后的 TOML，关闭流，再调用 `Publish-CodexFile` 从同目录切换到正式配置。Windows 的 `File.Replace` 会保留旧目标的 DACL，此处使用同卷重命名以保留已设置好的暂存文件 DACL。保持父目录、安全策略及其他文件的权限。首次读取现有配置时用 `GetAccessControl().GetSecurityDescriptorSddlForm(Access)` 取得其原 DACL（包括继承状态），以 `originalDacl` 记录在受访问控制的本轮事务项；恢复发布前通过 `Restore-VerifiedSnapshot` 的第五参数恢复原 DACL。合并还原或重建已删除目标时也按该规则处理。旧记录无此字段时沿用现存目标 DACL，缺目标时保留私有权限。发布前复核原件、目标摘要和记录的权限状态。调用前校验源和目标父目录、文件类型、权限及事务 ID。还原时用同一命令从 `.bak` 复制到配置文件同目录的独占暂存文件。整批预检通过，且真实配置仍匹配预检状态后，再原子替换。每次还原都核对写回结果，成功后才清理索引。

```powershell
function Copy-VerifiedSnapshot([string]$source, [string]$destination, [string]$expected) {
    $inputFile = [IO.File]::OpenRead($source)
    try {
        $outputFile = New-CodexPrivateStream $destination
        try { $inputFile.CopyTo($outputFile); $outputFile.Flush($true) }
        finally { $outputFile.Dispose() }
    } finally { $inputFile.Dispose() }
    $sha = [Security.Cryptography.SHA256]::Create()
    $stream = [IO.File]::OpenRead($destination)
    try { $actual = [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-', '') }
    finally { $stream.Dispose(); $sha.Dispose() }
    if ($actual -ine $expected) { throw 'restoreConflict' }
}
function New-CodexPrivateStream([string]$path) {
    $user = [Security.Principal.WindowsIdentity]::GetCurrent().User
    $acl = New-Object Security.AccessControl.FileSecurity
    $acl.SetAccessRuleProtection($true, $false)
    $acl.AddAccessRule([Security.AccessControl.FileSystemAccessRule]::new($user, 'FullControl', 'Allow'))
    return [IO.FileStream]::new($path, [IO.FileMode]::CreateNew,
        [Security.AccessControl.FileSystemRights]::FullControl, [IO.FileShare]::None,
        4096, [IO.FileOptions]::None, $acl)
}
function Publish-CodexFile([string]$stage, [string]$target) {
    if (-not ('CodexFilePublish' -as [type])) {
        Add-Type -TypeDefinition 'using System.Runtime.InteropServices; public static class CodexFilePublish { [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)] public static extern bool MoveFileEx(string source, string target, uint flags); }'
    }
    if (-not [CodexFilePublish]::MoveFileEx($stage, $target, 9)) {
        throw [ComponentModel.Win32Exception]::new([Runtime.InteropServices.Marshal]::GetLastWin32Error())
    }
}
function Restore-VerifiedSnapshot([string]$backup, [string]$target, [string]$before, [string]$after, [string]$originalDacl) {
    $stage = $target + '.' + [Guid]::NewGuid().ToString('N') + '.tmp'
    try {
        Copy-VerifiedSnapshot $backup $stage $before
        $sha = [Security.Cryptography.SHA256]::Create()
        $stream = [IO.File]::OpenRead($target)
        try { $current = [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-', '') }
        finally { $stream.Dispose(); $sha.Dispose() }
        if ($current -ine $after) { throw 'restoreConflict' }
        $acl = [IO.File]::GetAccessControl($target)
        if ($originalDacl) { $acl.SetSecurityDescriptorSddlForm($originalDacl, [Security.AccessControl.AccessControlSections]::Access) }
        [IO.File]::SetAccessControl($stage, $acl)
        Publish-CodexFile $stage $target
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

报告 `phase=verify`，在无项目覆盖的空目录直接调用 `run_command`。对于 Desktop，把 `<probe>` 换成上述同包 Codex 运行时绝对路径；CLI 目标用其已核验 program（JS 包另将 script 绝对路径插入 args 首位）。直接运行真实客户端，禁止 shell、管道、回显、包装脚本或代发 HTTP 请求充当探针。

```json
{"purpose":"probe","program":"<probe>","args":["exec","--ephemeral","--skip-git-repo-check","--sandbox","read-only","--json","Reply with only <challenge>"],"cwd":"<空目录>"}
```

`run_command` 从客户端原始 stdout 识别完整 challenge。Pi 同时检查退出码为 0、JSONL 中本轮出现 `turn.completed`，且最后一条 `item.completed` 的 `agent_message` 正文去除首尾空白后恰为本次 challenge。失败回合、提示词或日志出现 challenge 均不能提交。失败先 recover；仅明确模型不兼容时按 candidates 换模型并重新配置、验证。鉴权失败停止。通过后按事务提交 saved，用 `write` 在任务工作目录写 `skill-result.json`。桌面结果形如 `{"entry":{"program":"GUI 实际绝对路径","args":[],"desktop":true,"model":"实测模型","version":"实际包版本","hashes":["GUI SHA-256"],"probe":"同包运行时实际绝对路径","probeHash":"运行时 SHA-256"},"challenge":"本次 challenge 原值"}`。摘要一律小写十六进制。CLI 写 `desktop=false`，hashes 依次对应 program、可选 script，JS 入口另填 script；args 只含正常启动参数。

## 发布清单

```json
{
  "schemaVersion": 2,
  "name": "setup-codex",
  "version": "3.0.2",
  "platform": "codex",
  "displayName": "Codex Desktop",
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
      "kind": "desktop",
      "product": "codex-desktop",
      "version": "26.1201.5006",
      "adapter": "codex-desktop-responses",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "responses"
      },
      "lifecycle": {
        "minimum": "26.1201.5006",
        "maximum": "26.1201.5006",
        "channels": [
          "msstore"
        ],
        "desktop": {
          "package": "9PLM9XGG6VKS",
          "publisher": "CN=50BDFD77-8903-4850-9FFE-6E8522F64D5B",
          "application": "OpenAI.Codex_2p2nqsd0c76g0",
          "executable": "ChatGPT.exe"
        }
      }
    },
    {
      "os": "windows",
      "arch": "arm64",
      "kind": "desktop",
      "product": "codex-desktop",
      "version": "26.1123.13983",
      "adapter": "codex-desktop-responses",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "responses"
      },
      "lifecycle": {
        "minimum": "26.1123.13983",
        "maximum": "26.1123.13983",
        "channels": [
          "msstore"
        ],
        "desktop": {
          "package": "9PLM9XGG6VKS",
          "publisher": "CN=50BDFD77-8903-4850-9FFE-6E8522F64D5B",
          "application": "OpenAI.Codex_2p2nqsd0c76g0",
          "executable": "ChatGPT.exe"
        }
      }
    },
    {
      "os": "macos",
      "arch": "x64",
      "kind": "desktop",
      "product": "codex-desktop",
      "version": "26.1201.41126",
      "adapter": "codex-desktop-responses",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "responses"
      },
      "lifecycle": {
        "minimum": "26.1201.41126",
        "maximum": "26.1201.41126",
        "channels": [
          "homebrew"
        ],
        "desktop": {
          "package": "chatgpt",
          "publisher": "2DC432GLL2",
          "application": "com.openai.codex",
          "executable": "ChatGPT"
        }
      }
    },
    {
      "os": "macos",
      "arch": "arm64",
      "kind": "desktop",
      "product": "codex-desktop",
      "version": "26.1201.41126",
      "adapter": "codex-desktop-responses",
      "connection": {
        "baseUrl": "https://token-matrix.com",
        "protocol": "responses"
      },
      "lifecycle": {
        "minimum": "26.1201.41126",
        "maximum": "26.1201.41126",
        "channels": [
          "homebrew"
        ],
        "desktop": {
          "package": "chatgpt",
          "publisher": "2DC432GLL2",
          "application": "com.openai.codex",
          "executable": "ChatGPT"
        }
      }
    }
  ]
}
```
