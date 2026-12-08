import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { createHash, randomUUID } from "node:crypto";
import { createReadStream } from "node:fs";
import { chmod, copyFile, mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { isAbsolute, join } from "node:path";
import { test } from "node:test";
import { promisify } from "node:util";

const markdown = await readFile(new URL("./fixtures/legacy-skills/setup-gemini/SKILL.md", import.meta.url), "utf8");
const [instructions, release] = markdown.replaceAll("\r\n", "\n").split("\n## 发布清单\n");
function jsonBlock(section: string) {
  const block = section.match(/^```json\n([\s\S]*?)\n```$/m);
  assert.ok(block);
  return JSON.parse(block[1]);
}
const manifest = jsonBlock(release);
const probe = jsonBlock(instructions);

test("发布清单只提供六个原生 agy 制品", () => {
  const pairs = [];
  for (const target of manifest.targets) {
    pairs.push(target.os + "/" + target.arch);
    assert.equal(target.product, "antigravity-cli");
    assert.equal(target.kind, "cli");
    assert.equal(target.connection.protocol, "gemini");
    assert.equal(target.runtimes, undefined);
    assert.match(target.artifact.sha256, /^[a-f0-9]{64}$/);
    assert.deepEqual(target.artifact.install, target.os === "windows"
      ? { operation: "copyExecutable" } : { operation: "extractExecutable", member: "antigravity" });
  }
  assert.deepEqual(pairs.sort(), ["linux/arm64", "linux/x64", "macos/arm64", "macos/x64", "windows/arm64", "windows/x64"]);
});

test("Pi 探针直接向原生程序传参，通过凭据映射提供任务 Key", () => {
  assert.equal(probe.purpose, "probe");
  assert.equal(probe.command, undefined);
  assert.equal(probe.credential, undefined);
  assert.deepEqual(probe.credentialEnv, { GEMINI_API_KEY: "task" });
  assert.deepEqual(probe.env, { GOOGLE_GEMINI_BASE_URL: "<服务根地址>" });
  assert.ok(probe.program && probe.cwd);
  assert.deepEqual(probe.args.slice(0, 4), ["--model", "gemini-api://<model>", "-p", "Return a JSON object with challenge equal to <challenge>"]);
  const receipt = instructions.match(/`(\{"entry":.+?\})`/);
  assert.ok(receipt);
  assert.deepEqual(JSON.parse(receipt[1]).entry.args, []);
  assert.doesNotMatch(instructions, /token-matrix-actions|verify_client|prepare_gemini|fetch_artifact|connection_files/);
});

const source = process.env.AGENT_INIT_TEST_AGY_BINARY;
const execute = promisify(execFile);
test("真实 agy 安装探针使用绑定模型，普通调用按持久标签路由", { skip: !source, timeout: 100000 }, async (t) => {
  assert.ok(source && isAbsolute(source));
  const root = await mkdtemp(join(tmpdir(), "agy-skill-"));
  t.after(() => rm(root, { recursive: true, force: true, maxRetries: 12, retryDelay: 250 }));
  const windows = process.platform === "win32";
  const program = join(root, windows ? "agy.exe" : "agy");
  await copyFile(source, program);
  await chmod(program, 0o700);
  if (windows) {
    const hash = createHash("sha256");
    for await (const chunk of createReadStream(program)) hash.update(chunk);
    const target = manifest.targets.find((item: {os: string, arch: string}) => item.os === "windows" && item.arch === process.arch);
    assert.equal(hash.digest("hex"), target.artifact.sha256);
  }
  const profile = join(root, "home");
  const cwd = join(root, "work");
  const settings = join(profile, ".gemini", "antigravity-cli");
  await mkdir(settings, { recursive: true });
  await mkdir(cwd);
  const settingsFile = join(settings, "settings.json");
  const label = "Gemini 3.8 Flash (High)";
  await writeFile(settingsFile, JSON.stringify({ modelProvider: "gemini", model: label }));
  let challenge: string;
  const key = randomUUID();
  const binding = "gemini-4-hydrogen";
  let expectedModel: string;
  let matchingRequests = 0;
  const gateway = createServer(async (req, res) => {
    if (new URL(req.url || "/", "http://localhost").pathname !== "/v1beta/models/" + expectedModel + ":streamGenerateContent" || req.headers["x-goog-api-key"] !== key) {
      res.writeHead(403).end();
      return;
    }
    let body = "";
    for await (const chunk of req) body += chunk;
    if (!body.includes("Return a JSON object with challenge equal to " + challenge)) {
      res.writeHead(400).end();
      return;
    }
    matchingRequests++;
    const content = { role: "model", parts: [{ functionCall: { name: "finish", args: { challenge } } }] };
    res.writeHead(200, { "content-type": "text/event-stream" });
    res.end("data: " + JSON.stringify({ candidates: [{ content, finishReason: "STOP" }] }) + "\n\n");
  });
  await new Promise<void>(resolve => gateway.listen(0, "127.0.0.1", resolve));
  t.after(() => { gateway.closeAllConnections(); gateway.close(); });
  const address = gateway.address();
  assert.ok(address && typeof address !== "string");
  const origin = "http://127.0.0.1:" + address.port;
  const env: NodeJS.ProcessEnv = { HOME: profile, USERPROFILE: profile, APPDATA: profile, LOCALAPPDATA: profile,
    TMPDIR: root, TEMP: root, TMP: root, PATH: process.env.PATH, SystemRoot: process.env.SystemRoot,
    HTTP_PROXY: origin, HTTPS_PROXY: origin, NO_PROXY: "127.0.0.1,localhost",
    GOOGLE_GEMINI_BASE_URL: origin, GEMINI_API_KEY: key };
  async function verify(template: string[], expected: string) {
    challenge = "OK-" + randomUUID();
    expectedModel = expected;
    matchingRequests = 0;
    const args = template.map(arg => arg.replace("<model>", binding).replace("<challenge>", challenge));
    const { stdout } = await execute(program, args, { cwd, env, timeout: 85000, windowsHide: true });
    const result = JSON.parse(stdout);
    assert.ok(matchingRequests > 0);
    assert.equal(result.error, undefined);
    assert.equal(result.status, "SUCCESS");
    assert.equal(result.structured_output.challenge, challenge);
  }
  await verify(probe.args, binding);
  assert.equal(JSON.parse(await readFile(settingsFile, "utf8")).model, label);
  const ordinary = probe.args.slice(2);
  assert.ok(!ordinary.includes("--model"));
  await verify(ordinary, "gemini-3.8-flash");
  for (const model of [binding, "gemini-api://" + binding, undefined]) {
    await writeFile(settingsFile, JSON.stringify({ modelProvider: "gemini", model }));
    await verify(ordinary, "gemini-3.1-pro-preview");
  }
});

// 执行 Pi 收到的 Skill 原文，使用一次性的 HKCU 子键，覆盖旧值且不触碰真实环境。
test("Windows 旧 Key 无绑定时覆盖，手动还原到本轮写前的值与注册表类型", {skip: process.platform !== "win32"}, async () => {
  const functions = instructions.match(/```powershell\n(function Read-AgyValue[\s\S]+?)\n```/);
  assert.ok(functions);
  const script = functions[1] + `
$ErrorActionPreference = 'Stop'
$path = 'Software\\AgentInitTests\\${randomUUID()}'
$reg = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($path)
try {
  $reg.SetValue('GEMINI_API_KEY', '%USERPROFILE%/A', [Microsoft.Win32.RegistryValueKind]::ExpandString)
  $original = Read-AgyValue $reg 'GEMINI_API_KEY' | ConvertTo-Json | ConvertFrom-Json
  $originalUrl = Read-AgyValue $reg 'GOOGLE_GEMINI_BASE_URL'
  Write-AgyValue $reg 'GEMINI_API_KEY' @{present=$true; kind='String'; data='B'}
  Write-AgyValue $reg 'GOOGLE_GEMINI_BASE_URL' @{present=$true; kind='String'; data='https://example.invalid'}
  $beforeC = Read-AgyValue $reg 'GEMINI_API_KEY'
  Write-AgyValue $reg 'GEMINI_API_KEY' @{present=$true; kind='String'; data='C'}
  Write-AgyValue $reg 'GEMINI_API_KEY' $beforeC
  if ($reg.GetValue('GEMINI_API_KEY') -cne 'B') { throw 'rollback' }
  Write-AgyValue $reg 'GEMINI_API_KEY' @{present=$true; kind='String'; data='C'}
  Write-AgyValue $reg 'GEMINI_API_KEY' $original
  Write-AgyValue $reg 'GOOGLE_GEMINI_BASE_URL' $originalUrl
  $value = Read-AgyValue $reg 'GEMINI_API_KEY'
  if ($value.kind -ne 'ExpandString' -or $value.data -cne '%USERPROFILE%/A' -or (Read-AgyValue $reg 'GOOGLE_GEMINI_BASE_URL').present) { throw 'restore' }
} finally { $reg.Dispose(); [Microsoft.Win32.Registry]::CurrentUser.DeleteSubKey($path) }
`;
  await execute('powershell.exe', ['-NoProfile','-NonInteractive','-EncodedCommand',Buffer.from(script,'utf16le').toString('base64')]);
});

test('Windows PowerShell 5.1 验证待办的 null，并保留原摘要未知的旧绑定', { skip: process.platform !== 'win32' }, async t => {
  const root = await mkdtemp(join(tmpdir(), 'agy-pending-'));
  t.after(() => rm(root, { recursive: true, force: true }));
  const functions = ['Copy-VerifiedSnapshot', 'Set-AgyPendingHashes'].map(name => {
    const block = instructions.match(new RegExp('```powershell\\n(function ' + name + '[\\s\\S]+?)\\n```'));
    assert.ok(block);
    return block[1];
  });
  const script = join(root, 'exercise.ps1');
  await writeFile(script, '\ufeff' + functions.join('\n') + `
$ErrorActionPreference = 'Stop'
$marker = Join-Path $PSScriptRoot 'antigravity-gateway-binding.json'
$settings = Join-Path $PSScriptRoot 'settings.json'
[IO.File]::WriteAllText($marker, 'marker')
$digest = Get-AgySnapshotHash $marker
$entry = [ordered]@{ path=$marker; id='abc'; before=@{}; after=$null }
Set-AgyPendingHashes $entry $false $null $true $digest
$json = ConvertTo-AgyPendingJson @($entry) @($marker)
if ($json -notmatch '"before":null' -or $json[0] -ne '[') { throw 'missing literal null or array' }
function Expect-Rejection([scriptblock]$operation) {
    try { & $operation | Out-Null } catch { if ($_.Exception.Message -eq 'restoreConflict') { return }; throw }
    throw 'unexpected acceptance'
}
$entry.before = @{}
Expect-Rejection { ConvertTo-AgyPendingJson @($entry) @($marker) }
function Journal($entry) { ConvertTo-Json -InputObject @($entry) -Depth 8 -Compress }
$entry.path = $settings
Expect-Rejection { Repair-AgyPendingJson (Journal $entry) @($settings) $marker }
$entry.path = $marker
$entry.after = '0' * 64
Expect-Rejection { Repair-AgyPendingJson (Journal $entry) @($marker) $marker }
$entry.after = $digest
$repaired = Repair-AgyPendingJson (Journal $entry) @($marker) $marker
$items = Read-AgyPendingArray $repaired @($marker)
if ($items[0].before -cne $digest -or (Get-AgySnapshotHash ($marker+'.abc.bak')) -cne $digest -or
    (Get-AgySnapshotHash ($marker+'.abc.bak.preserved')) -cne $digest) { throw 'lost marker' }
if ((Repair-AgyPendingJson $repaired @($marker) $marker) -cne $repaired) { throw 'retry changed valid journal' }
$environment = Join-Path $PSScriptRoot 'antigravity-environment'
$paths = @($settings, $environment, $marker)
$three = foreach ($path in $paths) { @{ path=$path; id='transaction_1'; before=$digest; after=$digest } }
$json = ConvertTo-AgyPendingJson $three $paths
$entries = Read-AgyPendingArray $json $paths
if ($entries.Count -ne 3) { throw 'nested array' }
for ($i=0; $i -lt $entries.Count; $i++) {
    if ($entries[$i].path -cne $paths[$i]) { throw 'recovery received invalid index' }
}
[IO.File]::WriteAllText(($marker+'.abc.bak'), 'unknown old value')
Expect-Rejection { Repair-AgyPendingJson (Journal $entry) @($marker) $marker }
if ([IO.File]::ReadAllText(($marker+'.abc.bak')) -cne 'unknown old value') { throw 'changed conflicting backup' }
`);
  await execute('powershell.exe', ['-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-File', script]);
});
