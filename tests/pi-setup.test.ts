import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import { comparable, verifyPublished } from "./desktop/suite-preflight.mjs";
import { execute, shell } from "../src-tauri/resources/pi/setup/setup-runtime.mjs";
import { catalogError, discoverPlatforms, rankModels } from "../src-tauri/resources/pi/setup/bootstrap.mjs";

test("线上预检只读取授权渠道并拒绝旧 Skill、缺失权限和错误 Key", async () => {
  const local = readFileSync(new URL('../skills/setup-suite/SKILL.md', import.meta.url), 'utf8');
  let markdown = local;
  const mock = async (url, options) => {
    assert.equal(options.redirect, 'error');
    if (options.headers.Authorization !== 'Bearer fixture') return new Response(null, {status:401});
    if (url.endsWith('/models')) return Response.json({data:[{id:'gpt-9',family:'gpt',tools:['Codex']}]});
    assert.equal(url, 'https://token-matrix.com/v1/setup/suite');
    return Response.json({object:'sub2api.setup_skill', platform:'suite', data:markdown});
  };
  assert.deepEqual(await verifyPublished('fixture', false, mock), ['codex']);
  const missing = (url, options) => url.endsWith('/setup/suite')
    ? Promise.resolve(new Response(null, {status:404})) : mock(url, options);
  assert.deepEqual(await verifyPublished('fixture', false, missing), ['codex']);
  await assert.rejects(verifyPublished('fixture', true, mock), /授权渠道不足/);
  await assert.rejects(verifyPublished('invalid', false, mock), /401/);
  markdown = '旧版安装说明';
  const all = (url, options) => url.endsWith('/models') ? Promise.resolve(Response.json({data:[
    {id:'gpt-9',family:'gpt',tools:['Codex']}, {id:'claude-9',family:'claude',tools:['Claude Code']},
    {id:'gemini-9',family:'gemini',tools:['Antigravity CLI']},
  ]})) : mock(url, options);
  assert.deepEqual(await verifyPublished('fixture', false, mock), ['codex']);
  await assert.rejects(verifyPublished('fixture', true, all), /线上 Skill 与本提交不同/);
  markdown = local.replace('"ccswitch": {', '"legacy-ccswitch": {');
  await assert.rejects(verifyPublished('fixture', true, all), /ccswitch 需要六个安装目标/);
});

test("线上预检允许服务端替换制品版本和下载源，其余内容必须一致", () => {
  const local = readFileSync(new URL('../skills/setup-suite/SKILL.md', import.meta.url), 'utf8').replaceAll('\r\n', '\n');
  const [, head, json, tail] = /^(.*```json\n)(.*?)(\n```.*)$/s.exec(local);
  const manifest = JSON.parse(json);
  for (const id of ['ccswitch', 'orca']) {
    const desktop = manifest.components[id].targets[0];
    desktop.artifact.urls.unshift('https://example.com/mirror');
    assert.equal(comparable(head + JSON.stringify(manifest) + tail), comparable(local));
    const broken = structuredClone(manifest);
    broken.components[id].targets[0].artifact.sha256 = '';
    assert.throws(() => comparable(head + JSON.stringify(broken) + tail), /SHA-256/);
    broken.components[id].targets.pop();
    assert.throws(() => comparable(head + JSON.stringify(broken) + tail), /六个安装目标/);
  }
  const target = manifest.components.claude.targets[0];
  target.version = '0.0.1';
  target.lifecycle.minimum = '0.0.1';
  target.artifact.urls = ['https://example.com/claude'];
  target.artifact.sha256 = '0'.repeat(64);
  const published = head + JSON.stringify(manifest, null, 2) + tail;
  assert.equal(comparable(published), comparable(local));
  assert.notEqual(comparable(published.replace('按下方发布清单', '按发布清单')), comparable(local));
  target.adapter = 'other';
  assert.notEqual(comparable(head + JSON.stringify(manifest, null, 2) + tail), comparable(local));
});

test("Pi honors a configured catalog ID or runtime model", () => {
  const rows = [
    { id: "gpt-9", family: "gpt", tools: ["Codex"] },
    { id: "balanced", model: "vendor/gpt-8", family: "gpt", tools: ["Codex"] },
  ];
  for (const id of ["balanced", "vendor/gpt-8"]) {
    assert.deepEqual(rankModels(rows, "Codex", "gpt", id).startup.map(c => c.model), ["vendor/gpt-8", "gpt-9"]);
  }
  assert.deepEqual(rankModels(rows, "Codex", "gpt", "missing").startup.map(c => c.model), ["gpt-9", "vendor/gpt-8"]);
});

test("模型目录把额度用完与其他 HTTP 400 区分开", () => {
  assert.equal(catalogError(400, "当前 API Key 的额度已用完"), "probeQuota");
  assert.equal(catalogError(400, "无效请求"), "network");
  assert.equal(catalogError(401), "invalidKey");
});

test("每个 family 只生成一个入口，客户端候选仍匹配 Skill 选中的工具", () => {
  const rows = [
    { id: "gpt-5.9", family: "gpt", family_name: "GPT", tools: ["Codex"], endpoints: ["POST /v1/responses"] },
    { id: "alias", model: "vendor/GPT-5.10", family: "gpt", tools: ["Codex", "Claude Code"] },
    { id: "opaque", family: "gemini", tools: ["Antigravity CLI"], created_at: "2024-01-01T00:00:00Z" },
    { id: "other", family: "gemini", tools: ["Claude Code", "Future CLI"] },
    { id: "claude-a", family: "claude", tools: ["Claude Code"] },
    { id: "gpt-image-1", family: "gpt", tools: ["Codex"] },
    { id: "gpt-privileged", protocols: ["responses"], compatible_engines: ["codex"] },
    { id: "gpt-reserve", family: "gpt", family_name: "GPT", tools: ["其他工具", "Claude Code", "Codex"], endpoints: ["POST /v1/responses", "POST /v1/messages", "POST /v1/chat/completions"] },
  ];
  const platforms = discoverPlatforms(rows);
  assert.deepEqual(platforms, [
    { family: "gpt", familyName: "GPT", tools: ["codex", "claude code", "其他工具"] },
    { family: "gemini", familyName: "gemini", tools: ["antigravity cli", "claude code", "future cli"] },
    { family: "claude", familyName: "claude", tools: ["claude code"] },
  ]);
  const rank = (tool, family) => rankModels(rows, tool, family);
  const result = rank("Antigravity CLI", "gemini");
  assert.deepEqual(result.group, platforms[1]);
  assert.deepEqual(result.startup.map(c => c.model), ["vendor/GPT-5.10", "gpt-5.9", "gpt-reserve"]);
  assert.equal(result.startup[1].source, "服务端点");
  assert.deepEqual(result.candidates.map(c => [c.candidate, c.model, c.created]), [[1, "opaque", 1704067200]]);
  assert.deepEqual(rank("Claude Code", "gemini").candidates.map(c => c.model), ["other"]);
  assert.throws(() => rank("Codex", "claude"), /noClientModel/);
  assert.throws(() => rank("Antigravity CLI", "claude"), /noClientModel/);
  assert.throws(() => rankModels([], "Claude Code", "claude"), /emptyModelList/);
  assert.throws(() => rankModels(rows.filter(r => r.family !== "gpt"), "Antigravity CLI", "gemini"), /noPiModel/);
  assert.deepEqual(discoverPlatforms([{ id: "gpt-unknown", tools: ["Codex"] }]), []);
});

test("探针计时只记录进程事件，首段 stdout 无需换行", async () => {
  const script = `process.stdout.write("first"); setTimeout(() => process.stdout.write("last"), 100)`;
  const out = await execute(process.execPath, ["-e", script], { measureProbe: true });
  assert.equal(out.code, 0);
  assert.equal(out.stdout, "firstlast");
  const { spawnMs, firstStdoutMs, exitMs } = out.probeTiming;
  assert.deepEqual(Object.keys(out.probeTiming).sort(), ["exitMs", "firstStdoutMs", "spawnMs"]);
  for (const ms of [spawnMs, firstStdoutMs, exitMs]) assert.ok(Number.isSafeInteger(ms) && ms >= 0);
  assert.ok(spawnMs <= firstStdoutMs && firstStdoutMs <= exitMs);
});

test("静默 shell 和只有 stderr 的失败探针都显式报告无 stdout", async () => {
  const silent = await shell("exit 0", { measureProbe: true });
  const failed = await execute(process.execPath, ["-e", 'console.error("private"); process.exitCode = 7'], { measureProbe: true });
  assert.equal(silent.code, 0);
  assert.equal(failed.code, 7);
  assert.match(failed.stderr, /private/);
  for (const out of [silent, failed]) {
    assert.equal(out.stdout, "");
    assert.equal(out.probeTiming.firstStdoutMs, null);
    assert.ok(Number.isSafeInteger(out.probeTiming.spawnMs));
    assert.ok(Number.isSafeInteger(out.probeTiming.exitMs));
    assert.ok(out.probeTiming.exitMs >= out.probeTiming.spawnMs);
    assert.doesNotMatch(JSON.stringify(out.probeTiming), /private/);
  }
  const ordinary = await execute(process.execPath, ["--version"]);
  assert.equal(Object.hasOwn(ordinary, "probeTiming"), false);
});
