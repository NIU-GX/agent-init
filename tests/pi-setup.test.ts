import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdir, mkdtemp, readFile, readdir, realpath, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import test from "node:test";
import { catalogError, discoverPlatforms, rankModels } from "../src-tauri/resources/pi/setup/bootstrap.mjs";
import { fetchArtifact } from "../src-tauri/resources/pi/setup/setup-runtime.mjs";
import { codexDesktopProbe } from "../src-tauri/resources/pi/setup/identity.mjs";

test("模型目录把额度用完与其他 HTTP 400 区分开", () => {
  assert.equal(catalogError(400, "当前 API Key 的额度已用完"), "probeQuota");
  assert.equal(catalogError(400, "无效请求"), "network");
  assert.equal(catalogError(401), "invalidKey");
});

test("macOS Codex Desktop 只选同包探针，兼容两种发行布局", async (t) => {
  const root = await realpath(await mkdtemp(join(tmpdir(), "codex-desktop-")));
  t.after(() => rm(root, { recursive: true, force: true }));
  const contents = join(root, "Codex.app", "Contents");
  const program = join(contents, "MacOS", "Codex");
  const resources = join(contents, "Resources");
  const legacy = join(resources, "codex");
  const nested = join(resources, "codex-cli", "CodexCLI.app", "Contents", "MacOS", "codex");
  const probe = () => codexDesktopProbe(program, "darwin");
  const hash = (body: string) => createHash("sha256").update(body).digest("hex");
  await assert.rejects(probe(), /desktopAdapterMissing/);
  await mkdir(dirname(nested), { recursive: true });
  await writeFile(legacy, "legacy");
  assert.deepEqual(await probe(), { probe: legacy, probeHash: hash("legacy") });
  await writeFile(nested, "nested");
  assert.deepEqual(await probe(), { probe: nested, probeHash: hash("nested") });
  await rm(dirname(nested), { recursive: true });
  const outside = join(root, "outside");
  await mkdir(outside);
  await writeFile(join(outside, "codex"), "other");
  await symlink(outside, dirname(nested), process.platform === "win32" ? "junction" : "dir");
  await assert.rejects(probe(), /unknownSource/);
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
  assert.throws(() => rank("Gemini CLI", "gemini"), /noClientModel/);
  assert.throws(() => rankModels([], "Claude Code", "claude"), /emptyModelList/);
  assert.throws(() => rankModels(rows.filter(r => r.family !== "gpt"), "Antigravity CLI", "gemini"), /noPiModel/);
  assert.deepEqual(discoverPlatforms([{ id: "gpt-unknown", tools: ["Codex"] }]), []);
});

test("Pi 下载工具拒绝错误摘要及未授权的重定向，取消时清理暂存，复用已验证缓存", async (t) => {
  const cache = await mkdtemp(join(tmpdir(), "setup-artifact-"));
  t.after(() => rm(cache, { recursive: true, force: true }));
  const bytes = Buffer.from("fixture");
  const sha256 = createHash("sha256").update(bytes).digest("hex");
  const record = { sha256, urls: ["https://example.invalid/test"], redirectOrigins: [] };
  const transfer = t.mock.method(globalThis, "fetch", async () => new Response("wrong"));
  const get = (signal) => fetchArtifact(record, cache, signal, () => {});
  await assert.rejects(get(undefined), /digestMismatch/);
  transfer.mock.mockImplementation(async () => Response.redirect("https://unlisted.invalid/file"));
  await assert.rejects(get(undefined), /downloadOrigin/);
  const controller = new AbortController();
  transfer.mock.mockImplementation(
    async () =>
      new Response(
        new ReadableStream({
          start(stream) {
            stream.enqueue(bytes);
            setTimeout(() => controller.abort(), 20);
          },
        }),
      ),
  );
  await assert.rejects(get(controller.signal));
  assert.deepEqual(await readdir(cache), []);
  transfer.mock.mockImplementation(async () => new Response(bytes));
  assert.deepEqual(await readFile(await get(undefined)), bytes);
  const requests = transfer.mock.callCount();
  await get(undefined);
  assert.equal(transfer.mock.callCount(), requests);
  const sha512 = createHash("sha512").update(bytes).digest("hex");
  const published = { sha512, urls: record.urls, redirectOrigins: [] };
  const download = () => fetchArtifact(published, cache, undefined, () => {});
  transfer.mock.mockImplementation(async () => new Response("wrong"));
  await assert.rejects(download(), /digestMismatch/);
  transfer.mock.mockImplementation(async () => new Response(bytes));
  assert.deepEqual(await readFile(await download()), bytes);
  const verified = transfer.mock.callCount();
  await download();
  assert.equal(transfer.mock.callCount(), verified);
});
