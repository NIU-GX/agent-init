import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { mkdir, mkdtemp, readFile, readdir, realpath, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { delimiter, dirname, join } from "node:path";
import test from "node:test";
import { catalogError, discoverPlatforms, rankModels } from "../src-tauri/resources/pi/setup/bootstrap.mjs";
import { fetchArtifact } from "../src-tauri/resources/pi/setup/setup-runtime.mjs";
import { codexDesktopProbe, identify, locateAgy } from "../src-tauri/resources/pi/setup/identity.mjs";

test("agy 在旧目录自动更新后，核实官方稳定版并保留最低版本和文件身份检查", async (t) => {
  const root = await realpath(await mkdtemp(join(tmpdir(), "agy-release-")));
  t.after(() => rm(root, { recursive: true, force: true }));
  const windows = process.platform === "win32";
  const dir = join(root, "1.5.23");
  const name = windows ? "agy.exe" : "agy";
  const program = join(dir, name);
  await mkdir(dir);
  await writeFile(program, "official stable binary");
  assert.equal(await locateAgy([dir, dir].join(delimiter)), program);
  assert.equal(await locateAgy("", dir), program);
  await writeFile(join(root, name), "different program");
  assert.equal(await locateAgy([root, dir].join(delimiter)), null);

  async function artifact(content: string) {
    if (windows) return Buffer.from(content);
    await writeFile(join(root, "antigravity"), content);
    execFileSync("tar", ["-czf", "fixture.tgz", "antigravity"], { cwd: root });
    return readFile(join(root, "fixture.tgz"));
  }
  const old = await artifact("previous binary");
  const stable = await artifact("official stable binary");
  const hash = (bytes: Buffer) => createHash("sha512").update(bytes).digest("hex");
  const install = windows ? { operation: "copyExecutable" } : { operation: "extractExecutable", member: "antigravity" };
  const ctx = { root, platform: "antigravity", target: { product: "antigravity-cli", kind: "cli",
    version: "1.5.23", lifecycle: { minimum: "1.5.23", maximum: "1.5.23" },
    artifact: { sha512: hash(old), urls: ["https://fixture.example/old"], redirectOrigins: [], install } } };
  const release = { version: "1.5.24", sha512: hash(stable),
    url: "https://storage.googleapis.com/antigravity-public/antigravity-cli/1.5.24-123/stable" };
  const os = windows ? "windows" : process.platform;
  const arch = process.arch === "x64" ? "amd64" : process.arch;
  const request = t.mock.method(globalThis, "fetch", async (url: string | URL) => {
    if (String(url) === ctx.target.artifact.urls[0]) return new Response(old);
    if (String(url) === release.url) return new Response(stable);
    assert.equal(String(url), `https://antigravity-cli-auto-updater-974169037036.us-central1.run.app/manifests/${os}_${arch}.json`);
    return Response.json(release);
  });
  const check = () => identify(ctx, program);
  const entry = await check();
  assert.equal(entry.version, "1.5.24");
  const requests = request.mock.callCount();
  assert.deepEqual(await identify(ctx, program, undefined, undefined, entry.version, entry), entry);
  assert.equal(request.mock.callCount(), requests);
  ctx.target.lifecycle.minimum = "1.5.25";
  await assert.rejects(check(), /versionMismatch/);
  ctx.target.lifecycle.minimum = "1.5.23";
  await writeFile(program, "tampered");
  await assert.rejects(identify(ctx, program, undefined, undefined, entry.version, entry), /instanceChanged/);
  await assert.rejects(check(), /unknownSource|installedModified/);
});

test("Claude 原生入口可复用高于发布上限的官方版本，重开时复核已验证的摘要", async (t) => {
  const root = await mkdtemp(join(tmpdir(), "claude-release-"));
  t.after(() => rm(root, { recursive: true, force: true }));
  const program = join(root, process.platform === "win32" ? "claude.exe" : "claude");
  await writeFile(program, "fixture for a newer release");
  const checksum = createHash("sha256").update(await readFile(program)).digest("hex");
  const ctx = { root, platform: "claude", target: { product: "claude-code", kind: "cli",
    version: "2.1.310", lifecycle: { minimum: "2.1.310", maximum: "2.1.310", channels: ["native"] },
    artifact: { sha256: "0".repeat(64), install: { operation: "copyExecutable" } } } };
  const request = t.mock.method(globalThis, "fetch", async (url: string) => {
    assert.ok(url.endsWith("/claude-code-releases/3.0.0/manifest.json"));
    return Response.json({ version: "3.0.0", platforms: { [process.platform + "-" + process.arch]: { checksum } } });
  });
  const check = (version: string) => identify(ctx, program, undefined, undefined, version);
  await assert.rejects(check("2.0.9"), /versionMismatch/);
  const verified = await check("3.0.0");
  assert.equal(verified.version, "3.0.0");
  assert.deepEqual((await identify(ctx, program, undefined, undefined, verified.version, verified)).hashes, [checksum]);
  assert.equal(request.mock.callCount(), 1);
  await writeFile(program, "unrecognized file");
  await assert.rejects(check("3.0.0"), /unknownSource/);
});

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
