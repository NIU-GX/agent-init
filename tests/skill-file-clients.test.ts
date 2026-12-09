import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { randomBytes } from 'node:crypto';
import { mkdtemp, mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { isAbsolute, join } from 'node:path';
import test from 'node:test';
import { execute } from '../src-tauri/resources/pi/setup/setup-runtime.mjs';
import { parseSkill } from '../scripts/package-skills.mjs';


for (const platform of ['claude', 'codex']) {
  const { instructions } = parseSkill(await readFile(new URL(`./fixtures/legacy-skills/setup-${platform}/SKILL.md`, import.meta.url), 'utf8'));
  const [block] = instructions.replaceAll("\r\n", "\n").matchAll(/^```json\n(\{\s*"purpose"[\s\S]*?)\n```$/gm);
  assert.ok(block, `${platform} 缺少直接运行客户端的探针示例`);
  const probe: {purpose: string, program: string, args: string[], cwd: string} = JSON.parse(block[1]);

  test(`${platform} 发布正文使用直接执行的探针和可供离线调用的事务入口`, () => {
    assert.deepEqual(Object.keys(probe).sort(), ['args', 'cwd', 'program', 'purpose']);
    assert.equal(probe.purpose, 'probe');
    assert.equal(probe.program, platform === 'claude' ? '<program>' : '<probe>');
    assert.deepEqual(probe.args.filter(arg => arg.includes('<challenge>')), ['Reply with only <challenge>']);
    assert.doesNotMatch(instructions, /token-matrix-actions|verify_client|connection_files|fetch_artifact/);
    for (const suffix of ['ps1', 'sh']) assert.ok(instructions.includes(`skill-offline-${platform}.${suffix}`));
    for (const op of ['restore', 'remove', 'recover']) assert.ok(instructions.includes(`TOKEN_MATRIX_OPERATION=${op}`));
    const sample = JSON.parse(instructions.match(/`(\{"entry":.*?\})`/)![1]);
    assert.equal(sample.entry.desktop, platform === 'codex');
    assert.deepEqual(sample.entry.args, []);
    assert.equal(sample.entry.hashes.length, 1);
    if (platform === 'codex') assert.ok(sample.entry.probe && sample.entry.probeHash);
  });

  // 显式提供已核验的本机程序路径时，通过隔离的回环网关运行发布正文中的探针。
  const program = process.env[`AGENT_INIT_TEST_${platform.toUpperCase()}_PROBE`];
  test(`${platform} 真实客户端使用用户配置向回环网关返回本次挑战`, { skip: !program, timeout: 95000 }, async t => {
    assert.ok(program && isAbsolute(program));
    const root = await mkdtemp(join(tmpdir(), 'skill probe '));
    t.after(() => rm(root, { recursive: true, force: true, maxRetries: 5 }));
    const config = join(root, 'config'), cwd = join(root, 'work');
    await Promise.all([mkdir(config), mkdir(cwd)]);
    const key = randomBytes(20).toString('hex');
    const challenge = 'OK-' + randomBytes(16).toString('hex');
    const model = platform === 'claude' ? 'claude-sonnet-4-6' : 'gpt-5.4';
    let received = false;
    const gateway = createServer(async (req, res) => {
      if (req.headers.authorization !== `Bearer ${key}` && req.headers['x-api-key'] !== key) {
        res.writeHead(401).end();
        return;
      }
      if (req.url === '/v1/models') {
        res.writeHead(200, { 'Content-Type': 'application/json' }).end(JSON.stringify({ data: [{ id: model }] }));
        return;
      }
      const route = platform === 'claude' ? '/v1/messages' : '/v1/responses';
      if (req.url?.split('?')[0] !== route || req.method !== 'POST') {
        res.writeHead(404).end();
        return;
      }
      const chunks = [];
      for await (const chunk of req) chunks.push(chunk);
      const body = JSON.parse(Buffer.concat(chunks).toString());
      if (body.model !== model || !JSON.stringify(body.messages ?? body.input).includes(`Reply with only ${challenge}`)) {
        res.writeHead(400).end();
        return;
      }
      received = true;
      if (platform === 'claude' && !body.stream) {
        res.writeHead(200, { 'Content-Type': 'application/json' }).end(JSON.stringify({
          id: 'msg_test', type: 'message', role: 'assistant', model, stop_reason: 'end_turn',
          usage: { input_tokens: 10, output_tokens: 8 }, content: [{ type: 'text', text: challenge }],
        }));
        return;
      }
      res.writeHead(200, { 'Content-Type': 'text/event-stream' });
      function event(type: string, fields: object) {
        res.write(`event: ${type}\ndata: ${JSON.stringify({ type, ...fields })}\n\n`);
      }
      if (platform === 'claude') {
        event('message_start', { message: { id: 'msg_test', type: 'message', role: 'assistant', model,
          content: [], usage: { input_tokens: 10, output_tokens: 0 } } });
        event('content_block_start', { index: 0, content_block: { type: 'text', text: '' } });
        event('content_block_delta', { index: 0, delta: { type: 'text_delta', text: challenge } });
        event('content_block_stop', { index: 0 });
        event('message_delta', { delta: { stop_reason: 'end_turn' }, usage: { output_tokens: 8 } });
        event('message_stop', {});
      } else {
        const item = { id: 'msg_test', type: 'message', role: 'assistant', status: 'completed',
          content: [{ type: 'output_text', text: challenge, annotations: [] }] };
        const response = { id: 'resp_test', model, object: 'response', created_at: 1 };
        event('response.created', { response: { ...response, status: 'in_progress', output: [] } });
        event('response.output_item.added', { output_index: 0, item: { ...item, status: 'in_progress', content: [] } });
        event('response.output_text.delta', { output_index: 0, content_index: 0, item_id: item.id, delta: challenge });
        event('response.output_item.done', { output_index: 0, item });
        event('response.completed', { response: { ...response, status: 'completed', output: [item] } });
      }
      res.end();
    });
    await new Promise<void>(resolve => gateway.listen(0, '127.0.0.1', resolve));
    t.after(() => { gateway.closeAllConnections(); gateway.close(); });
    const address = gateway.address();
    assert.ok(address && typeof address === 'object');
    const base = `http://127.0.0.1:${address.port}`;
    const env: NodeJS.ProcessEnv = { ...process.env };
    for (const name of Object.keys(env)) {
      if (/^(ANTHROPIC_|CLAUDE_|OPENAI_|CODEX_|TOKEN_MATRIX_|AGENT_INIT_|NODE_OPTIONS$)/i.test(name)) delete env[name];
    }
    Object.assign(env, { HOME: root, USERPROFILE: root, CODEX_HOME: config, CLAUDE_CONFIG_DIR: config, NO_PROXY: '127.0.0.1' });
    if (platform === 'claude') {
      await writeFile(join(config, 'settings.json'), JSON.stringify({ model: 'claude-sonnet-4-6', env: {
        ANTHROPIC_BASE_URL: base, ANTHROPIC_AUTH_TOKEN: key, CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: '1',
      } }));
    } else {
      await writeFile(join(config, 'config.toml'), `model_provider = "OpenAI"\nmodel = "gpt-5.4"\n[model_providers.OpenAI]\nname = "OpenAI"\nbase_url = "${base}/v1"\nwire_api = "responses"\nrequires_openai_auth = false\nexperimental_bearer_token = "${key}"\n`);
    }
    const args = probe.args.map(arg => arg.replace('<challenge>', challenge));
    const { code, stdout } = await execute(program, args, { cwd, env, timeout: 85000 });
    assert.equal(code, 0);
    assert.ok(!stdout.includes(key));
    assert.ok(received);
    if (platform === 'claude') {
      const reply = JSON.parse(stdout);
      assert.equal(reply.type, 'result');
      assert.equal(reply.subtype, 'success');
      assert.equal(reply.is_error, false);
      assert.equal(reply.result.trim(), challenge);
    } else {
      const events = stdout.trim().split(/\r?\n/).map(line => JSON.parse(line));
      assert.equal(events.at(-1)?.type, 'turn.completed');
      const last = events.findLast(e => e.type === 'item.completed' && e.item.type === 'agent_message');
      assert.equal(last?.item.text.trim(), challenge);
    }
  });
}

test('受管 Claude 可在旧进程运行时升级且拒绝覆盖已改变的入口', { skip: process.platform !== 'win32' }, async t => {
  const root = await mkdtemp(join(tmpdir(), 'claude upgrade '));
  t.after(() => rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 }));
  const markdown = await readFile(new URL('./fixtures/legacy-skills/setup-claude/SKILL.md', import.meta.url), 'utf8');
  const recipe = markdown.replaceAll('\r\n', '\n').match(/```powershell\n(function Publish-ClaudeEntry[\s\S]*?)\n```/);
  assert.ok(recipe);
  const script = join(root, 'test.ps1');
  await writeFile(script, '\ufeff' + recipe[1] + `
$ErrorActionPreference = 'Stop'
$entry = Join-Path $PSScriptRoot 'client.exe'
$source = Join-Path $env:SystemRoot 'System32/whoami.exe'
[IO.File]::Copy((Join-Path $env:SystemRoot 'System32/ping.exe'), $entry)
function Get-TestHash($p) { [BitConverter]::ToString([Security.Cryptography.SHA256]::Create().ComputeHash([IO.File]::ReadAllBytes($p))).Replace('-','') }
$oldHash = Get-TestHash $entry
$newHash = Get-TestHash $source
$process = Start-Process -FilePath $entry -ArgumentList '-t','127.0.0.1' -WindowStyle Hidden -PassThru
try {
  try { Publish-ClaudeEntry $source $entry ('0'*64) $newHash; throw 'unexpected success' }
  catch { if ($_.Exception.Message -ne 'instanceChanged') { throw } }
  if ((Get-TestHash $entry) -ne $oldHash) { throw 'overwrote unknown entry' }
  Publish-ClaudeEntry $source $entry $oldHash $newHash
  Publish-ClaudeEntry $source $entry $oldHash $newHash
  if ($process.HasExited -or (Get-TestHash $entry) -ne $newHash) { throw 'upgrade failed' }
} finally { if (!$process.HasExited) { $process.Kill() }; $process.WaitForExit(); $process.Dispose() }
`);
  const result = await execute('powershell.exe', ['-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-File', script], { cwd: root });
  assert.equal(result.code, 0, result.stderr);
});
