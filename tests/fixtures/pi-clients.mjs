// 隔离客户端与 Pi 模型共用一个回环 HTTP 服务。客户端必须从磁盘读取配置并完成鉴权。
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { createServer } from 'node:http';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const script = fileURLToPath(import.meta.url);
const [operation, ...args] = process.argv.slice(2);
const read = path => JSON.parse(readFileSync(path, 'utf8'));
const digest = path => createHash('sha256').update(readFileSync(path)).digest('hex');

if (operation === 'configure') {
  const [path] = args;
  const key = process.env.TOKEN_MATRIX_API_KEY;
  assert.ok(key, '配置命令缺少本次凭据');
  writeFileSync(path, key, { mode: 0o600 });
} else if (operation === 'probe') {
  const [config, challenge] = args;
  assert.equal(process.env.TOKEN_MATRIX_API_KEY, undefined);
  const { url, model, credential } = read(config);
  const response = await fetch(url, {
    method: 'POST', headers: { Authorization: `Bearer ${readFileSync(credential, 'utf8')}` },
    body: JSON.stringify({ model, challenge }),
  });
  assert.equal(response.status, 200);
  const answer = await response.json();
  console.log(JSON.stringify({ type: 'start' }));
  console.log(JSON.stringify({ message: { content: [answer] } }));
} else if (operation === 'serve') {
  const [root, scenario] = args;
  const key = process.env.TOKEN_MATRIX_API_KEY;
  const model = 'fixture-target';
  const config = join(root, 'client.json');
  const credential = join(root, 'credential');
  const trace = join(root, 'trace.json');
  const state = { requested: false, wroteResult: false };
  let context;
  function quote(value) {
    const escape = process.platform === 'win32' ? "''" : "'\\''";
    return "'" + value.replaceAll("'", escape) + "'";
  }
  const command = (process.platform === 'win32' ? '& ' : '') +
    [process.execPath, script, 'configure', credential].map(quote).join(' ');
  let step = 0;
  let sessions = 0;
  let retriedSuiteInference = false;
  function next(body) {
    if (!body.messages.some(message => message.role === 'tool')) {
      step = 0;
      sessions++;
      assert.ok(sessions <= 2);
    }
    const last = body.messages.at(-1).content;
    const call = (name, args) => ({ role: 'assistant', tool_calls: [{ index: 0, id: `call_${step}`,
      type: 'function', function: { name, arguments: JSON.stringify(args) } }] });
    if (scenario === 'suite') {
      switch (++step) {
        case 1: return call('read', {path: 'active-skill/SKILL.md'});
        case 2: assert.ok(last.includes('name: setup-suite')); return call('read', {path: 'setup-context.json'});
        case 3: context=JSON.parse(last); assert.equal(context.operation, 'installComponent');
          return call('run_command', {purpose:'checkVersion', program:process.execPath, args:['--version']});
        case 4: assert.equal(JSON.parse(last).code, 0);
          return call('write', {path:'skill-result.json',content:JSON.stringify({challenge:context.challenge,version:'1.2.3',program:process.execPath})});
        default: return {role:'assistant',content:'完成'};
      }
    }
    switch (++step) {
      case 1:
        const prompt = JSON.stringify(last);
        assert.ok(prompt.includes('active-skill/SKILL.md') && prompt.includes('setup-context.json'));
        assert.ok(!prompt.includes('fixture-probe-v1') && !prompt.includes('failureCodes'));
        return call('read', { path: 'active-skill/SKILL.md' });
      case 2:
        assert.ok(last.includes('fixture-probe-v1'));
        return call('read', { path: 'setup-context.json' });
      case 3:
        context = JSON.parse(last);
        if (sessions === 2) assert.ok(context.retryReason);
        assert.equal(context.operation, 'install');
        assert.equal(context.platform, 'claude');
        assert.equal(context.target.kind, 'cli');
        assert.equal(context.binding.model, model);
        assert.equal(context.root, root);
        assert.ok(context.candidates.some(row => row.model === model));
        assert.ok(context.challenge);
        const failure = body.tools.find(t => t.function.name === 'setup_failure').function.parameters;
        assert.deepEqual(failure.properties.cause.enum, context.failureCodes);
        assert.ok(context.failureCodes.includes('updatePermission'));
        assert.ok(!context.failureCodes.includes('private-fixture-cause'));
        return call('write', { path: config, content: JSON.stringify({ model: 'unbound', credential, url: url + '/client' }) });
      case 4: {
        const edit = { oldText: 'unbound', newText: model };
        const schema = body.tools.find(t => t.function.name === 'edit').function.parameters;
        return call('edit', schema.properties.edits ? { path: config, edits: [edit] } : { path: config, ...edit });
      }
      case 5:
        assert.equal(read(config).model, model);
        return call('write', { path: join(root, 'skill-offline-claude.' + (process.platform === 'win32' ? 'ps1' : 'sh')),
          content: process.platform === 'win32' ? "Remove-Item -LiteralPath 'credential' -ErrorAction SilentlyContinue\n" : 'rm -f ./credential\n' });
      case 6:
        if (scenario === 'retryExhausted' || (scenario === 'retryScript' && sessions === 1)) {
          return call('write', {path: join(root, 'skill-offline-claude.' + (process.platform === 'win32' ? 'ps1' : 'sh')), content: '# rewritten draft\n'});
        }
        return call('run_command', { purpose: 'checkDigest', program: process.execPath, args: ['-e', 'console.error("EACCES private-fixture-detail"); process.exit(7)'] });
      case 7:
        if (scenario === 'retryExhausted' || (scenario === 'retryScript' && sessions === 1)) {
          return {role: 'assistant', content: '已写入草稿'};
        }
        assert.equal(JSON.parse(last).code, 7);
        return call('run_command', { command, credential: true });
      case 8:
        assert.equal(JSON.parse(last).code, 0);
        if (scenario === 'restoreConflict') return call('setup_failure', {cause: 'restoreConflict'});
        if (['updatePermission', 'probeResponse', 'unknownCause'].includes(scenario)) {
          return call('setup_progress', {phase: 'upgrade'});
        }
        if (scenario === 'shell') {
          return call('run_command', { command: `echo ${quote(context.challenge)}` });
        }
        return call('run_command', { purpose: 'probe', program: process.execPath, args: [script, 'probe', config, context.challenge], cwd: root });
      case 9: {
        if (['updatePermission', 'probeResponse', 'unknownCause'].includes(scenario)) {
          return call('setup_failure', {cause: scenario === 'unknownCause' ? 'private-fixture-cause' : scenario});
        }
        const { code, stdout } = JSON.parse(last);
        assert.equal(code, 0);
        assert.ok(stdout.includes(context.challenge));
        const entry = { program: process.execPath, script, args: [], desktop: false, model,
          version: '1.0.0', hashes: [digest(process.execPath), digest(script)] };
        state.wroteResult = true;
        writeFileSync(trace, JSON.stringify(state));
        return call('write', { path: 'skill-result.json', content: JSON.stringify({ entry, challenge: context.challenge }) });
      }
      default: return { role: 'assistant', content: '完成' };
    }
  }
  const server = createServer(async (request, response) => {
    try {
      assert.equal(request.headers.authorization, `Bearer ${key}`);
      let raw = '';
      for await (const part of request) raw += part;
      const body = JSON.parse(raw);
      if (request.url === '/client') {
        assert.equal(body.model, model);
        assert.equal(body.challenge, context.challenge);
        state.requested = true;
        response.end(JSON.stringify(scenario === 'substring' ? `prefix-${context.challenge}` : context.challenge));
        return;
      }
      assert.equal(request.url, '/v1/chat/completions');
      assert.ok(!raw.includes(key), '密钥进入了模型请求');
      if (scenario === 'suite' && body.model === 'gpt-unavailable') {
        response.writeHead(400, { 'content-type': 'application/json' });
        response.end(JSON.stringify({error:{message:'model_not_found'}}));
        return;
      }
      if (scenario === 'suite' && step === 3 && !retriedSuiteInference) {
        retriedSuiteInference = true;
        response.writeHead(429, { 'content-type': 'application/json' });
        response.end(JSON.stringify({error:{message:'rate_limit_exceeded private-retry-fixture'}}));
        return;
      }
      const delta = next(body);
      const chunk = (delta, finish_reason) => 'data: ' + JSON.stringify({ id: 'fixture', created: 1,
        object: 'chat.completion.chunk', model: 'gpt-pi', choices: [{ index: 0, delta, finish_reason }] }) + '\n\n';
      response.writeHead(200, { 'content-type': 'text/event-stream' });
      response.end(chunk(delta, null) + chunk({}, delta.tool_calls ? 'tool_calls' : 'stop') + 'data: [DONE]\n\n');
    } catch (error) {
      console.error(`模型夹具失败，第 ${step} 步`, error.message.replaceAll(key, '***'));
      response.writeHead(400).end();
    }
  });
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  const url = `http://127.0.0.1:${server.address().port}`;
  console.log(url);
} else {
  throw Error('未知夹具操作');
}
