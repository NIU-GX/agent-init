import assert from "node:assert/strict";
import { mkdtemp, readdir, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { once } from "node:events";
import { test } from "node:test";
import { feedbackServer, verifyKey } from "../server/feedback.mjs";

test("统一 Skill 接口校验 Key，并提供与发布文件相同的正文", async () => {
  const server = feedbackServer(tmpdir(), async auth => auth === 'Bearer fixture' ? 200 : 403);
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  try {
    const origin = `http://127.0.0.1:${server.address().port}`;
    const url = origin + '/v1/setup/suite';
    assert.equal((await fetch(url)).status, 401);
    assert.equal((await fetch(url, {headers:{Authorization:'Bearer wrong'}})).status, 403);
    const response = await fetch(url, {headers:{Authorization:'Bearer fixture'}});
    assert.equal(response.status, 200);
    assert.deepEqual(await response.json(), {object:'sub2api.setup_skill',platform:'suite',
      data:await readFile(new URL('../skills/setup-suite/SKILL.md', import.meta.url), 'utf8')});
    assert.equal((await fetch(origin + '/v1/setup/chatgpt')).status, 404);
  } finally { await new Promise<void>(resolve => server.close(() => resolve())); }
});

test("接收端使用同域模型列表鉴权，拒绝重定向及异常成功页", async () => {
  for (const [status, body, result] of [[200, '{"data":[]}', 200], [200, "<html/>", 503], [403, "", 403], [302, "", 503]] as const) {
    const verified = await verifyKey("Bearer fixture", async (url: string, init: RequestInit) => {
      assert.equal(url, "https://token-matrix.com/v1/models");
      assert.equal(new Headers(init.headers).get("authorization"), "Bearer fixture");
      assert.equal(init.redirect, "error");
      return new Response(body, { status });
    });
    assert.equal(verified, result);
  }
});

test("反馈使用 Bearer 鉴权，只有已保存的脱敏报告返回编号", async () => {
  const dir = await mkdtemp(join(tmpdir(), "feedback-test-"));
  const key = "fixture-credential";
  const server = feedbackServer(dir, async (auth: string) => auth === "Bearer " + key ? 200 : 401);
  try {
    server.listen(0, "127.0.0.1");
    await once(server, "listening");
    const url = "http://127.0.0.1:" + server.address().port + "/v1/feedback";
    const report = {
      schemaVersion: 1, appVersion: "0.1.4", host: { os: "windows", arch: "x86_64" },
      platform: null, stage: "catalog", task: null, piModel: null, clientModel: null, elapsedSeconds: null,
      categories: ["密钥与权限", "客户端连接"], description: "界面提示错误 " + key, logs: "[startup] 启动安装助手",
    };
    const post = (credential: string, body: object) => fetch(url, {
      method: "POST", headers: { Authorization: "Bearer " + credential, "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
    assert.equal((await post("wrong", report)).status, 401);
    assert.equal((await post(key, { ...report, stage: "other" })).status, 400);
    assert.equal((await post(key, { ...report, family: 42 })).status, 400);
    assert.equal((await post(key, { ...report, family: "f".repeat(65) })).status, 400);
    assert.equal((await post(key, { ...report, logs: "x".repeat(256 * 1024) })).status, 413);
    assert.deepEqual(await readdir(dir), []);
    const response = await post(key, report);
    assert.equal(response.status, 201);
    const { id } = await response.json();
    assert.match(id, /^[a-f0-9-]{36}$/);
    const saved = await readFile(join(dir, id + ".json"), "utf8");
    assert.ok(!saved.includes(key));
    assert.deepEqual(JSON.parse(saved).categories, report.categories);
    assert.equal(JSON.parse(saved).logs, report.logs);
    assert.equal(JSON.parse(saved).keyFingerprint.length, 16);
    assert.equal(JSON.parse(saved).family, null);
    const task = { id: "agent-init-pi-Ab12", phase: "download", status: "running", message: "下载中",
      startedAt: 123456, preparation: "upgrade", downloaded: 0, total: 100, installed: false, canRetry: false, needsArtifacts: true };
    const qualified = await post(key, { ...report, platform: "codex", family: "gpt", task: { ...task, rawOutput: "private" } });
    assert.equal(qualified.status, 201);
    const stored = JSON.parse(await readFile(join(dir, (await qualified.json()).id + ".json"), "utf8"));
    assert.deepEqual(stored.task, task);
    assert.equal(stored.platform, "codex");
    assert.equal(stored.family, "gpt");
  } finally {
    await new Promise<void>(resolve => server.close(() => resolve()));
    await rm(dir, { recursive: true, force: true });
  }
});
