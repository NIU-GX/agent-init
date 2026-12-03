import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdtemp, readFile, readdir, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { rankModels } from "../src-tauri/resources/pi/setup/bootstrap.mjs";
import { fetchArtifact } from "../src-tauri/resources/pi/setup/setup-runtime.mjs";

test("Pi 启动模型独立排序，选模时保留全部候选和旧清单私有模型", () => {
  const target = { connection: { protocol: "gemini" }, models: ["private"] };
  const rank = (rows) => rankModels(rows, "gemini", target);
  const result = rank([
    { id: "gpt-5.9", capabilities: ["tools"], created: 1700000000 },
    { id: "vendor-alias", model: "vendor/GPT-5.10" },
    { id: "embedding-only", protocols: [] },
    { id: "private" },
  ]);
  assert.deepEqual(
    result.startup.map((c) => c.model),
    ["vendor/GPT-5.10", "gpt-5.9", "private"],
  );
  assert.equal(result.candidates.length, 4);
  assert.equal(result.candidates[0].created, 1700000000);
  assert.equal(result.candidates[1].created, null);
  assert.equal(rank([{ id: "gpt-5", created: 1800000000000 }]).candidates[0].created, 1800000000);
  assert.equal(result.startup[2].api, "google-generative-ai");
  assert.equal(
    rank([
      { id: "gpt-5", created: "1700000000" },
      { id: "gemini-3", created: 1800000000000 },
    ]).startup[0].model,
    "gemini-3",
  );
  assert.equal(
    rank([{ id: "gpt-5.2-2025-02-01" }, { id: "gpt-5.2-2025-10-01" }]).startup[0].model,
    "gpt-5.2-2025-10-01",
  );
  assert.equal(
    rank([
      { id: "gpt-5.10" },
      { id: "claude-sonnet-4-5", capabilities: ["tools"] },
      { id: "claude-3-7-sonnet", capabilities: ["tools"] },
    ]).startup[0].model,
    "claude-sonnet-4-5",
  );
  assert.throws(() => rank([]), /emptyModelList/);
  assert.throws(() => rank([{ id: "gpt-image" }]), /noPiModel/);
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
});
