import { createHash, randomUUID } from "node:crypto";
import { mkdir, readFile, rename, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const maxBytes = 256 * 1024;
const stages = new Set(["catalog", "configuration", "preparing", "installing", "ready", "failed", "cancelled"]);

const categories = new Set(["密钥与权限", "平台识别", "下载与安装", "客户端连接", "其他"]);

export async function verifyKey(authorization, request = fetch) {
  const response = await request("https://token-matrix.com/v1/models", {
    headers: { Authorization: authorization },
    redirect: "error",
    signal: AbortSignal.timeout(10_000),
  });
  if (response.status !== 200) {
    await response.body?.cancel();
    return [401, 403, 429].includes(response.status) ? response.status : 503;
  }
  const chunks = [];
  let size = 0;
  if (!response.body) return 503;
  for await (const chunk of response.body) {
    size += chunk.length;
    if (size > 1024 * 1024) return 503;
    chunks.push(chunk);
  }
  try {
    return Array.isArray(JSON.parse(Buffer.concat(chunks).toString("utf8"))?.data) ? 200 : 503;
  } catch { return 503; }
}

function reply(res, status, body = {}) {
  res.writeHead(status, { "Content-Type": "application/json", "Cache-Control": "no-store" });
  res.end(JSON.stringify(body));
}

function taskSnapshot(task) {
  if (!task) return null;
  const snapshot = { phase: task.phase, status: task.status, message: task.message };
  if (typeof task.id === "string" && /^[a-zA-Z0-9._-]{1,128}$/.test(task.id)) snapshot.id = task.id;
  for (const field of ["startedAt", "downloaded", "total"]) {
    if (Number.isSafeInteger(task[field]) && task[field] >= 0) snapshot[field] = task[field];
  }
  for (const field of ["installed", "canRetry", "needsArtifacts"]) {
    if (typeof task[field] === "boolean") snapshot[field] = task[field];
  }
  if (["install", "upgrade", "reuse"].includes(task.preparation)) snapshot.preparation = task.preparation;
  return snapshot;
}

function valid(report) {
  const optionalString = (v, max) => v === null || (typeof v === "string" && v.length <= max);
  return report?.schemaVersion === 1 && stages.has(report.stage) &&
    typeof report.appVersion === "string" && report.appVersion.length <= 64 &&
    ["windows", "macos", "linux"].includes(report.host?.os) &&
    typeof report.host.arch === "string" && report.host.arch.length <= 32 &&
    optionalString(report.platform, 64) && (report.family === undefined || optionalString(report.family, 64)) &&
    optionalString(report.piModel, 256) &&
    optionalString(report.clientModel, 256) &&
    (report.elapsedSeconds === null || Number.isSafeInteger(report.elapsedSeconds) && report.elapsedSeconds >= 0) &&
    (report.task === null || typeof report.task?.phase === "string" && report.task.phase.length <= 32 &&
      typeof report.task.status === "string" && report.task.status.length <= 32 &&
      typeof report.task.message === "string" && report.task.message.length <= 1024) &&
    (report.categories === undefined || (Array.isArray(report.categories) &&
      report.categories.length <= categories.size && report.categories.every(value => categories.has(value)))) &&
    typeof report.description === "string" && [...report.description].length <= 1000 &&
    typeof report.logs === "string";
}

// 接收端只监听反向代理后的回环地址，支持人员通过服务器目录读取报告。
export function feedbackServer(directory, authenticate = verifyKey) {
  return createServer({ requestTimeout: 30_000 }, async (req, res) => {
    const suite = req.url === "/v1/setup/suite" && req.method === "GET";
    if (!suite && (req.url !== "/v1/feedback" || req.method !== "POST")) return reply(res, 404);
    const auth = req.headers.authorization;
    if (!auth || !/^Bearer [!-~]{1,4096}$/.test(auth)) return reply(res, 401);
    if (suite) {
      try {
        const status = await authenticate(auth);
        if (status !== 200) return reply(res, status);
        const data = await readFile(new URL('../skills/setup-suite/SKILL.md', import.meta.url), 'utf8');
        return reply(res, 200, {object: 'sub2api.setup_skill', platform: 'suite', data});
      } catch { return reply(res, 503); }
    }
    if (req.headers["content-type"]?.split(";")[0] !== "application/json") return reply(res, 415);
    if (Number(req.headers["content-length"]) > maxBytes) return reply(res, 413);
    try {
      const chunks = [];
      let length = 0;
      for await (const chunk of req) {
        length += chunk.length;
        if (length > maxBytes) return reply(res, 413);
        chunks.push(chunk);
      }
      let report;
      try { report = JSON.parse(Buffer.concat(chunks).toString("utf8")); }
      catch { return reply(res, 400); }
      if (!valid(report)) return reply(res, 400);
      let authStatus;
      try { authStatus = await authenticate(auth); }
      catch { return reply(res, 503); }
      if (authStatus !== 200) return reply(res, authStatus);
      const key = auth.slice(7);
      const id = randomUUID();
      const record = {
        id, receivedAt: new Date().toISOString(),
        keyFingerprint: createHash("sha256").update(key).digest("hex").slice(0, 16),
        schemaVersion: 1, appVersion: report.appVersion, host: { os: report.host.os, arch: report.host.arch },
        platform: report.platform, family: report.family ?? null, stage: report.stage, elapsedSeconds: report.elapsedSeconds,
        task: taskSnapshot(report.task),
        piModel: report.piModel, clientModel: report.clientModel, categories: [...new Set(report.categories ?? [])], description: report.description, logs: report.logs,
      };
      const content = JSON.stringify(record, (_field, value) =>
        typeof value === "string" ? value.replaceAll(key, "[已隐藏]") : value, 2);
      await mkdir(directory, { recursive: true, mode: 0o700 });
      const temp = join(directory, id + ".tmp");
      try {
        await writeFile(temp, content, { mode: 0o600, flag: "wx" });
        await rename(temp, join(directory, id + ".json"));
      } finally {
        await rm(temp, { force: true });
      }
      reply(res, 201, { id });
    } catch {
      reply(res, 500);
    }
  });
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  const directory = process.env.FEEDBACK_DIR;
  if (!directory) throw new Error("请将 FEEDBACK_DIR 设为反馈存储目录。");
  feedbackServer(resolve(directory)).listen(Number(process.env.PORT ?? 8787), "127.0.0.1");
}
